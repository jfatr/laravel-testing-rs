// Finds the tests of a suite, compiles them, and says what stops the ones that don't translate.
import {createHash} from 'node:crypto';
import {globSync, readFileSync} from 'node:fs';
import {join} from 'node:path';
import {Compiler, Review, PLATFORMS, platformOf} from './compiler.mjs';
import {RUNTIME, snake, string} from './names.mjs';
import * as t from './types.mjs';
import {open} from './typescript.mjs';

const TYPES = ['Credentials', 'Day', 'Direction', 'Failure', 'Flow', 'Frame', 'Mobile', 'MobileLocator', 'Platform', 'Regex', 'TextPattern', 'Value'];

export async function compile(root, profile = {}) {
  const files = globSync('**/*.ts', {cwd: root, exclude: (name) => name === 'node_modules'}).sort();
  const suites = files.filter((file) => file.endsWith('.e2e.ts'));
  if (!suites.length) throw new Error(`No *.e2e.ts in ${root}`);
  const project = await open(root, files.map((file) => join(root, file)));
  try {
    // Without its packages every type is unknown, and so is what each call does.
    const [wrong] = [...project.program.getSyntacticDiagnostics(), ...project.program.getSemanticDiagnostics()];
    if (wrong) throw new Error(`The suite has type errors, are its packages installed? ${wrong.fileName}: ${wrong.text}`);
    const compiler = new Compiler(project, root, profile);
    const compiled = suites.map((file) => new File(compiler, file, project.program.getSourceFile(join(root, file))).compile());
    return {compiler, files: compiled, version: project.ts.version};
  } finally {
    project.close();
  }
}

/** The values written in a list that a loop goes through. */
function written(compiler, node) {
  const {ts} = compiler;
  const given = compiler.bare(node);
  const declaration = ts.isIdentifier(given) ? ts.declaration(compiler.symbol(given)) : undefined;
  const list = compiler.bare(declaration?.initializer ?? given);
  return ts.isArrayLiteralExpression(list) ? list.elements : undefined;
}

/** The tests of a file. */
class File {
  constructor(compiler, file, source) {
    Object.assign(this, {compiler, ts: compiler.ts, file, source, tests: [], hooks: [], before: []});
    this.sha256 = createHash('sha256').update(source.text).digest('hex');
    this.module = compiler.module(source);
  }

  compile() {
    this.collect(this.source.statements, []);
    const names = new Map();
    for (const test of this.tests) {
      const name = `it_${snake(test.title.normalize('NFD').replace(/[^\w\s-]/g, '').trim().replace(/[\s-]+/g, '_')).replace(/_+/g, '_').slice(0, 90).replace(/_$/, '')}`;
      const times = (names.get(name) ?? 0) + 1;
      names.set(name, times);
      test.name = times > 1 ? `${name}_${times}` : name;
      this.compileTest(test);
    }
    return this;
  }

  collect(statements, around) {
    const {ts} = this;
    for (const node of statements) {
      const call = ts.isExpressionStatement(node) && ts.isCallExpression(node.expression) && node.expression;
      const callee = call ? call.expression.getText() : '';
      if (callee === 'test') this.tests.push(this.test(call, around));
      else if (callee === 'describe' || callee === 'test.describe') {
        const serial = call.arguments.some((one) => /serial:\s*true/.test(one.getText()) && ts.isObjectLiteralExpression(one));
        this.collect(call.arguments.at(-1).body.statements, [...around, {title: call.arguments[0].text, serial, seen: 0, options: call.arguments.length > 2 ? call.arguments[1] : undefined}]);
      } else if (callee === 'test.afterEach') this.hooks.push(call.arguments[0]);
      else if (callee.startsWith('test.')) this.before.push({node, reason: callee, call: callee});
      else if (ts.isForOfStatement(node) && /^\s*test\(/m.test(node.getText())) {
        const list = written(this.compiler, node.expression);
        for (const one of node.statement.statements) {
          const inner = ts.isExpressionStatement(one) && ts.isCallExpression(one.expression) && one.expression;
          if (!inner || inner.expression.getText() !== 'test') continue;
          // One test for each value, as the runner makes them.
          if (!list) this.tests.push({...this.test(inner, around), blocked: 'tests made in a loop'});
          else for (let position = 0; position < list.length; position++) this.tests.push({...this.test(inner, around), loop: {node, position}});
        }
      }
    }
  }

  test(call, around) {
    const {ts} = this;
    const [title] = call.arguments;
    const group = around.find((one) => one.serial);
    const blocked = group && group.seen++ ? 'goes on from what the test before it left' : undefined;
    const text = ts.isStringLiteralLike(title) ? title.text : title.getText();
    // The innermost list wins.
    const options = [...around.map((one) => one.options), call.arguments.length > 2 ? call.arguments[1] : undefined].filter(Boolean);
    return {node: call, title: [...around.map((one) => one.title), text].join(' '), callback: call.arguments.at(-1), blocked, options};
  }

  /** The platforms in the options of a test, or of the innermost group with some. */
  platforms({options, loop}) {
    const {compiler, ts} = this;
    const field = (object, name) => {
      const list = compiler.bare(object);
      if (!ts.isObjectLiteralExpression(list)) throw new Error('not an object');
      return list.properties.find((one) => one.name?.getText() === name)?.initializer;
    };
    let only = PLATFORMS;
    for (const given of options) {
      let node;
      try {
        node = field(given, 'platforms');
        // `sale.platforms`, where the test is made once for each `sale`.
        if (node && loop && ts.isPropertyAccessExpression(node) && node.expression.getText() === loop.node.initializer.declarations[0].name.getText())
          node = field(written(compiler, loop.node.expression)[loop.position], node.name.text);
        if (!node) continue;
        const names = written(compiler, node).map((one) => compiler.bare(one).text);
        only = PLATFORMS.filter((one) => names.includes(one));
      } catch (reason) {
        compiler.keep(new Review(node ?? given, 'platforms that are not written in the file', {call: 'platforms'}));
      }
    }
    return only;
  }

  /** `#[ignore]` with its reason, when the options of a test or of a group around it skip it. */
  ignored({options}) {
    const {compiler, ts} = this;
    let ignored = '';
    for (const given of options) {
      const object = compiler.bare(given);
      const field = ts.isObjectLiteralExpression(object) && object.properties.find((one) => one.name?.getText() === 'skip');
      if (!field) continue;
      const why = field.initializer && compiler.bare(field.initializer);
      if (why && ts.isStringLiteralLike(why)) ignored = why.text ? `#[ignore = ${string(why.text)}]\n` : ignored;
      else if (why?.kind === ts.SyntaxKind.TrueKeyword) ignored ||= '#[ignore]\n';
      else if (why?.kind !== ts.SyntaxKind.FalseKeyword) compiler.keep(new Review(field, 'skip that is not written in the file', {call: 'skip'}));
    }
    return ignored;
  }

  compileTest(test) {
    const {compiler, ts} = this;
    const item = {
      source: test.title, name: test.name, declaration: test.node, module: this.module, ...compiler.at(test.node),
      errors: [], calls: [], dropped: [], structs: new Set(), uses: new Set(), data: new Set(), test: true, code: '', platforms: PLATFORMS
    };
    test.item = item;
    compiler.within(item, () => {
      for (const {node, reason, call} of this.before) compiler.keep(new Review(node, reason, {call}));
      if (test.blocked) compiler.keep(new Review(test.node, test.blocked, {call: test.blocked}));
      item.platforms = this.platforms(test);
      const needs = compiler.profile.needs?.[this.file];
      if (needs) compiler.keep(new Review(test.node, `needs a factory: ${needs}`, {call: 'data of an earlier file'}));
      const [fixtures] = test.callback.parameters;
      if (fixtures && ts.isIdentifier(fixtures.name) === false) {
        for (const element of fixtures.name.elements) {
          const name = (element.propertyName ?? element.name).getText();
          if (!['app', 'device', 'screen', 'platform'].includes(name)) compiler.keep(new Review(element, `the fixture ${name}`, {call: name}));
        }
      }
      const values = test.loop ? compiler.valueOfLoop(test.loop) : '';
      const given = Object.entries(compiler.profile.given?.[this.file] ?? {}).map(([scene, what]) => `// ${what.replace(/\s+/g, ' ')}\n${compiler.use('given')}(${string(scene)}).await;\n`).join('');
      let body = given + values + compiler.body(test.callback, t.none);
      const hooks = this.hooks.filter((hook) => {
        const cleans = compiler.onlyCleans(hook.body);
        if (cleans) compiler.drop(hook, 'a test starts without the data that others made');
        return !cleans;
      });
      const after = hooks.map((hook) => compiler.body(hook, t.none));
      if (after.length) {
        compiler.use('attempt');
        body = `let outcome = attempt(async {\n${body}\n}).await;\n${after.join('\n')}\nif let Err(failure) = outcome {\nfailure.resume();\n}`;
      }
      const source = `/// ${test.title.replace(/\s+/g, ' ')}\n/// ${item.file}:${item.line}.`;
      if (!item.platforms.length) compiler.keep(new Review(test.node, 'a test that runs on no platform'));
      const only = item.platforms.length < PLATFORMS.length ? `if !runs_on(crate::platform(), &[${item.platforms.map(platformOf).join(', ')}]) {\nreturn;\n}\n` : '';
      const mobile = /\bmobile\b/.test(body) ? 'let mobile = &session;\n' : '';
      item.code = `${source}\n#[laravel_test]\n${this.ignored(test)}async fn ${item.name}(app: TestApp) {\n${only}let session = app.mobile(&crate::mobile_app()).await;\n${mobile}${body}\nsession.close().await;\n}`;
    });
  }
}

/** Every item a test reaches, itself first. */
export function reached(item) {
  const all = new Set([item]);
  for (const one of all) for (const call of one.calls) all.add(call.item);
  return [...all];
}

/** What stops a test, here or in the helpers it calls. */
export function review(item) {
  const errors = reached(item).flatMap((one) => one.errors.map((error) => ({...error, in: one.test ? undefined : one.source})));
  const loud = errors.filter((error) => !error.quiet);
  return loud.length ? loud : errors;
}

const texts = /r#*"[\s\S]*?"#*|"(?:[^"\\]|\\[\s\S])*"/g;

/** The Rust of the tests, with the helpers they reach. */
export function emit(files) {
  const modules = new Map();
  const structs = new Set();
  const methods = new Set();
  const tests = files.flatMap((file) => file.tests).map((test) => test.item).filter((item) => !review(item).length);
  const items = new Set(tests.flatMap((test) => reached(test)));
  for (const item of items) {
    if (!modules.has(item.module)) modules.set(item.module, []);
    modules.get(item.module).push(item);
    item.structs.forEach((struct) => structs.add(struct));
    item.data.forEach((method) => methods.add(method));
  }
  // One that opens it and calls nothing names it too.
  const data = new Set([...items].flatMap((item) => [...item.code.replace(texts, '""').matchAll(/\b(\w+)::open\(\)/g)].map(([, name]) => name)));
  const module = (name, code, attribute = '') => {
    const bare = code.replace(texts, '""').replace(/\/\/\/.*/g, '');
    const types = [...structs].map((struct) => struct.name).filter((one) => name !== 'types' && new RegExp(`\\b${one}\\b`).test(bare)).sort();
    const sources = [...data].filter((one) => name !== 'data' && new RegExp(`\\b${one}\\b`).test(bare)).sort();
    const calls = (one) => new RegExp(`(?<![\\w.:])${one}\\(`).test(bare);
    const runtime = [...TYPES.filter((one) => new RegExp(`\\b${one}\\b`).test(bare)), ...RUNTIME.filter(calls)];
    return `${attribute}mod ${name} {\n${[
      sources.length && `use super::data::{${sources.join(', ')}};`,
      types.length && `use super::types::{${types.join(', ')}};`,
      calls('credentials') && 'use crate::credentials;',
      runtime.length && `use laravel_testing::mobile::{${runtime.join(', ')}};`,
      bare.includes('#[laravel_test]') && 'use laravel_testing::{TestApp, laravel_test};',
      /\bDuration::/.test(bare) && 'use std::time::Duration;'
    ].filter(Boolean).join('\n')}\n\n${code}\n}`;
  };
  const parts = [];
  if (structs.size) {
    const code = [...structs].sort((a, b) => (a.name < b.name ? -1 : 1)).map((struct) => {
      const borrows = t.borrows(struct);
      const derive = `Clone, Debug${t.empties(struct) ? ', Default' : ''}`;
      const serde = [struct.read && 'Deserialize', struct.written && 'Serialize'].filter(Boolean);
      const read = serde.length ? `#[derive(${serde.map((one) => `serde::${one}`).join(', ')})]\n#[serde(crate = "laravel_testing::mobile::serde")]\n` : '';
      const renamed = (field) => (serde.length ? `${snake(field.name) !== field.name ? `#[serde(rename = "${field.name}")]\n` : ''}${field.t.k === 'json' ? '#[serde(default)]\n' : ''}` : '');
      return `#[derive(${derive})]\n${read}pub(crate) struct ${struct.name}${borrows ? "<'a>" : ''} {\n${struct.fields.map((field) => `${renamed(field)}pub(crate) ${snake(field.name)}: ${t.owned(field.t, "'a")},`).join('\n')}\n}`;
    }).join('\n\n');
    parts.push(module('types', `${[...structs].some((struct) => struct.read || struct.written) ? 'use laravel_testing::mobile::serde;\n\n' : ''}${code}`, '/// The objects the helpers pass around.\n#[allow(dead_code)]\n'));
  }
  if (data.size || methods.size) {
    const own = (name) =>
      [...methods].filter((method) => method.on === name).sort((a, b) => a.at.line - b.at.line).map((method) => {
        const takes = method.params.map((parameter, index) => `, ${parameter.name}: ${method.takes[index]}`).join('');
        const given = method.params.map((parameter) => parameter.name).join(', ');
        return `/// \`${method.source}\` of ${method.at.file}:${method.at.line}.\npub(crate) async fn ${method.name}(${name ? `&self${takes}` : takes.slice(2)})${method.gives === '()' ? '' : ` -> ${method.gives}`} {\n${name ? 'self.0' : 'data()'}.call("${method.source}", json!([${given}])).await\n}`;
      });
    const code = [...data].sort().map((name) => {
      return `#[derive(Clone, Debug)]\npub(crate) struct ${name}(Data);\n\nimpl ${name} {\npub(crate) fn open() -> Self {\nSelf(data())\n}\n\n${own(name).join('\n\n')}\n}`;
    }).concat(own(undefined)).join('\n\n');
    parts.push(module('data', `use laravel_testing::mobile::{${data.size ? 'Data, ' : ''}data, json};\n\n${code}`, '/// What the tests make and read without the app. The project answers each call.\n'));
  }
  for (const [name, list] of [...modules].sort(([a], [b]) => (a < b ? -1 : 1))) {
    list.sort((a, b) => a.test === b.test ? a.line - b.line : a.test ? 1 : -1);
    parts.push(module(name, list.map((item) => item.code).join('\n\n')));
  }
  return {code: parts.join('\n\n'), tests};
}
