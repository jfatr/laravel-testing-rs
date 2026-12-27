// Finds the tests of a suite, compiles them, and says what stops the ones that don't translate.
import {createHash} from 'node:crypto';
import {globSync, readFileSync} from 'node:fs';
import {join} from 'node:path';
import {CLEAN, Compiler, Review, PLATFORMS, platformOf} from './compiler.mjs';
import {RUNTIME, TYPES, snake, string, unique, unquoted} from './names.mjs';
import * as t from './types.mjs';
import {open} from './typescript.mjs';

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

/** The hooks that run before a test, which nothing here has. */
const EARLIER = ['beforeEach', 'beforeAll', 'afterAll'];
const REGISTERS = new Set(['test', 'describe', 'afterEach', ...EARLIER]);
/** What changes the tests around it, and is not one. */
const HOOKS = new Set(['afterEach', ...EARLIER, 'configure', 'use']);
/** What says something about the test that runs, or makes another `test`. */
const INSIDE = new Set(['extend', 'info', 'step']);
/** The options of a test that a run of cargo has no use for. */
const INERT = new Set(['tags', 'timeout', 'retries', 'trace', 'video', 'agent', 'agentContext']);
const READ = new Set(['platforms', 'skip', 'serial']);

/** The tests of a file. */
class File {
  constructor(compiler, file, source) {
    Object.assign(this, {compiler, ts: compiler.ts, file, source, tests: [], hooks: [], before: []});
    this.sha256 = createHash('sha256').update(source.text).digest('hex');
    this.module = compiler.module(source);
    const K = this.ts.SyntaxKind;
    /** What a file declares doesn't run until something uses it. */
    this.declarations = new Set([
      K.FunctionDeclaration, K.InterfaceDeclaration, K.TypeAliasDeclaration, K.EnumDeclaration, K.ImportEqualsDeclaration, K.EmptyStatement
    ]);
  }

  compile() {
    this.collect(this.source.statements, []);
    this.tell();
    const names = this.compiler.scope(this.module);
    for (const test of this.tests)
      test.name = unique(`it_${snake(test.title.normalize('NFD').replace(/[^\w\s-]/g, '').trim().replace(/[\s-]+/g, '_')).replace(/_+/g, '_').slice(0, 90).replace(/_$/, '')}`, names, '_');
    for (const test of this.tests) this.compileTest(test);
    return this;
  }

  /**
   * What `callee` registers, by the name its package gives it: `test`, `afterEach`, `test.only`. A
   * constant of the suite stands for what it holds, and `extended` for a `test` with fixtures of its
   * own, or that comes from something that isn't followed.
   */
  registration(callee) {
    const bare = this.compiler.bare(callee);
    return this.named(bare) ?? (this.isTest(bare) ? 'extended' : undefined);
  }

  /** Whether `node` is a `test` of the package, by its type. */
  isTest(node) {
    const {checker, types} = this.compiler;
    const symbol = checker.getTypeAtLocation(node).getSymbol();
    return symbol?.name === 'TestAPI' && types.external(symbol);
  }

  named(bare) {
    const {compiler, ts} = this;
    if (ts.isPropertyAccessExpression(bare)) {
      const on = this.registration(bare.expression);
      const name = bare.name.text;
      if (on !== 'test') return on && `${on}.${name}`;
      return name !== 'test' && REGISTERS.has(name) ? name : `test.${name}`;
    }
    if (ts.isCallExpression(bare)) {
      const made = this.registration(bare.expression);
      if (made === 'test.extend' && !bare.arguments.length) return 'test';
      return made?.endsWith('.extend') ? 'extended' : undefined;
    }
    if (!ts.isIdentifier(bare)) return undefined;
    const symbol = compiler.symbol(bare);
    if (!symbol) return undefined;
    if (compiler.types.external(symbol)) return REGISTERS.has(symbol.name) ? symbol.name : undefined;
    const from = this.constant(bare);
    return from && this.registration(from);
  }

  /** What a registration makes when `call` runs it, or something else does: a `test`, a `hook`, or neither. */
  does(kind, call) {
    const names = kind.split('.');
    const name = names.at(-1);
    if (HOOKS.has(name)) return 'hook';
    if (INSIDE.has(name)) return undefined;
    // `test.skip(title, body)` is a test, and `test.skip(condition, reason)` skips the one that runs.
    if (name === 'skip' && call && names[0] !== 'describe') return [...call.arguments].some((one, index) => this.ts.isSpreadElement(one) || (index > 0 && this.isFunction(one))) ? 'test' : undefined;
    return 'test';
  }

  isFunction(node) {
    const type = this.compiler.checker.getTypeAtLocation(node);
    return !!(type.flags & this.ts.TypeFlags.Any) || type.getCallSignatures().length > 0;
  }

  /** What `node` registers when it runs, itself or through what it names of the suite: a `test`, or only a `hook`. */
  registers(node) {
    const {compiler, ts} = this;
    this.registering ??= new Map();
    let found;
    // It stops at the first test.
    const add = (does) => {
      found = does ?? found;
      return found === 'test';
    };
    const visit = (one) => {
      if (ts.isCallExpression(one)) {
        const kind = this.registration(one.expression);
        if (kind) {
          const does = this.does(kind, one);
          return add(does) || (!does && one.arguments.some(visit));
        }
      }
      if (ts.isPropertyAccessExpression(one)) {
        const kind = this.named(one);
        if (kind) return add(this.does(kind));
      }
      if (ts.isIdentifier(one)) {
        const symbol = compiler.symbol(one);
        if (!symbol) return false;
        // By its name only: a field or a variable that holds a `test` registers nothing until it's called.
        const kind = this.named(one);
        if (kind) return add(this.does(kind));
        if (compiler.types.external(symbol)) return false;
        const from = ts.declaration(symbol);
        if (!from || ts.isSourceFile(from) || (from.getSourceFile() === node.getSourceFile() && from.pos >= node.pos && from.end <= node.end)) return false;
        if (!this.registering.has(from)) {
          this.registering.set(from, undefined);
          this.registering.set(from, this.registers(from));
        }
        return add(this.registering.get(from));
      }
      return !!ts.forEachChild(one, (child) => visit(child) || undefined);
    };
    visit(node);
    return found;
  }

  collect(statements, around) {
    for (const node of statements) {
      try {
        this.run(node, this.ts.isExpressionStatement(node) ? node.expression : undefined, around);
      } catch (error) {
        const {reason} = error instanceof Review ? error : this.compiler.failed(node, error);
        this.stops(node, around, reason, this.blocked(node, around, reason));
      }
    }
  }

  /** A statement of a file or of a group, or what its arrow gives, and the expression that it runs. */
  run(node, expression, around) {
    const {ts} = this;
    const call = expression && ts.isCallExpression(expression) ? expression : undefined;
    const kind = call && this.registration(call.expression);
    if (kind === 'test') this.tests.push(this.test(call, around));
    else if (kind === 'describe') this.describe(call, around);
    else if (kind === 'afterEach') this.hook(call, around);
    else if (kind) {
      const named = kind === 'extended' ? 'a test with fixtures of its own' : EARLIER.includes(kind) ? `test.${kind}` : kind;
      // With one of these the others don't run.
      this.stops(node, kind.endsWith('.only') ? [] : around, named, this.does(kind, call) === 'test' && this.blocked(node, around, named));
    } else if (ts.isForOfStatement(node) && this.isLoopOfTests(node)) this.loop(node, around);
    else this.other(node, around);
  }

  /** What the tests around `node` need and don't have. It may stand for a test of its own, which says it once. */
  stops(node, around, reason, own) {
    if (own) this.tests.push(own);
    this.before.push({node, around, reason, call: reason, own, importing: this.importing});
  }

  /** A reason is told by the tests it stops. Without any, as in a group that has nothing else, one stands for them. */
  tell() {
    for (const one of this.before) {
      if (this.tests.some((test) => one.around.every((group) => test.around.includes(group)))) continue;
      this.importing = one.importing;
      one.own = this.blocked(one.node, one.around, one.reason);
      this.tests.push(one.own);
      this.importing = undefined;
    }
  }

  describe(call, around) {
    const {compiler, ts} = this;
    const given = call.arguments.length > 2 ? call.arguments[1] : undefined;
    const group = {title: this.title(call), options: given, seen: 0, serial: false};
    if (given) {
      try {
        const serial = this.fields(given).get('serial');
        const kind = serial && this.literal(serial)?.kind;
        group.serial = !serial || kind === ts.SyntaxKind.FalseKeyword ? false : kind === ts.SyntaxKind.TrueKeyword ? true : 'unknown';
      } catch (reason) {
        if (!(reason instanceof Review)) throw reason;
        group.serial = 'unknown';
      }
    }
    const body = this.functionOf(call.arguments.at(-1))?.body;
    if (!body) this.tests.push(this.blocked(call, around, 'a callback that is not written in the file'));
    else if (ts.isBlock(body)) this.collect(body.statements, [...around, group]);
    else this.run(body, compiler.bare(body), [...around, group]);
  }

  hook(call, around) {
    const callback = this.functionOf(call.arguments[0]);
    if (callback) this.hooks.push({callback, around});
    else this.before.push({node: call, around, reason: 'a callback that is not written in the file', call: 'test.afterEach'});
  }

  /** Whether a loop only makes tests, one for each value. */
  isLoopOfTests({statement}) {
    const {ts} = this;
    const inside = ts.isBlock(statement) ? statement.statements : [statement];
    return inside.length > 0 && [...inside].every((one) => ts.isExpressionStatement(one) && ts.isCallExpression(one.expression) && this.registration(one.expression.expression) === 'test');
  }

  loop(node, around) {
    const list = this.written(node.expression);
    for (const {expression} of this.ts.isBlock(node.statement) ? node.statement.statements : [node.statement]) {
      // One test for each value, as the runner makes them.
      if (!list) this.tests.push(this.blocked(expression, around, 'tests made in a loop'));
      else for (let position = 0; position < list.length; position++) this.tests.push({...this.test(expression, around), loop: {node, position}});
    }
  }

  /** A statement that isn't one of the above: nothing it does can be left out in silence. */
  other(node, around) {
    const {compiler, ts} = this;
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) this.loads(node, around);
    else if (ts.isModuleDeclaration(node)) {
      if (node.body && ts.isModuleBlock(node.body)) for (const one of node.body.statements) this.other(one, around);
      else if (node.body) this.other(node.body, around);
    } else if (ts.isClassDeclaration(node)) {
      for (const member of node.members) {
        if (ts.isClassStaticBlockDeclaration(member)) for (const one of member.body.statements) this.other(one, around);
        else if (ts.isPropertyDeclaration(member) && member.modifiers?.some(({kind}) => kind === ts.SyntaxKind.StaticKeyword)) this.constants(member, [member], around);
      }
    } else if (ts.isExportAssignment(node)) {
      const bare = compiler.bare(node.expression);
      if (ts.isIdentifier(bare) || ts.isFunctionLike(bare) || ts.isStringLiteralLike(bare) || ts.isNumericLiteral(bare)) return;
      if (ts.isObjectLiteralExpression(bare) || ts.isArrayLiteralExpression(bare) || ts.isClassExpression(bare)) this.constants(node, [{initializer: bare}], around);
      else this.runs(node, around);
    } else if (ts.isVariableStatement(node)) this.constants(node, node.declarationList.declarations, around);
    else if (!this.declarations.has(node.kind) && !(ts.isExpressionStatement(node) && ts.isStringLiteralLike(node.expression))) this.runs(node, around);
  }

  /** What runs when a file loads: it makes tests or hooks, or changes something that the tests can see. */
  runs(node, around) {
    const registers = this.registers(node);
    const reason = {test: 'tests registered in another way', hook: 'a hook registered in another way'}[registers] ?? 'a statement that runs when the file loads';
    this.stops(node, around, reason, registers === 'test' && this.blocked(node, around, reason));
  }

  /** A constant that needs review for something else stops only the tests that use it. */
  constants(node, values, around) {
    const {compiler, ts} = this;
    for (const one of values) {
      const {initializer} = one;
      if (!initializer || ts.isFunctionLike(compiler.bare(initializer))) continue;
      // Another name for `test`, which `registration` knows. What makes it may register something too.
      if (ts.isVariableDeclaration(one) && this.isConstant(one) && this.registration(initializer)) {
        const made = compiler.bare(initializer);
        if (ts.isCallExpression(made) && this.registers(made.expression)) this.runs(node, around);
        continue;
      }
      if (this.registers(initializer)) this.runs(node, around);
    }
  }

  /** What a file of the suite does when another one takes something of it, or only loads it. */
  loads(node) {
    const {compiler, ts} = this;
    const {moduleSpecifier: from} = node;
    if (!from || node.isTypeOnly || node.importClause?.isTypeOnly || node.importClause?.phaseModifier === ts.SyntaxKind.TypeKeyword) return;
    this.loaded ??= new Set([this.source.fileName]);
    const symbol = compiler.checker.getSymbolAtLocation(from);
    if (symbol && compiler.types.external(symbol)) return;
    const source = symbol && ts.declaration(symbol);
    // A file without imports or exports, of which nothing is known here.
    if (!source && /^[./]/.test(from.text)) this.stops(node, [], 'a statement that runs when the file loads');
    // `declare module`, declarations and data run nothing.
    if (!source || !ts.isSourceFile(source) || /\.d\.[cm]?ts$|\.json$/.test(source.fileName) || this.loaded.has(source.fileName)) return;
    this.loaded.add(source.fileName);
    const outer = this.importing;
    this.importing ??= node;
    try {
      for (const one of source.statements) this.other(one, []);
    } finally {
      this.importing = outer;
    }
  }

  title({arguments: [title]}) {
    return this.ts.isStringLiteralLike(title) ? title.text : title.getText();
  }

  /** What stands for tests that can't be told apart. */
  blocked(node, around, blocked) {
    this.follows(around);
    const text = node.getText().split('\n')[0].slice(0, 80);
    // One of another file is declared where this one imports it.
    return {node: this.importing ?? node, at: node, title: [...around.map((one) => one.title), text].join(' '), blocked, around, options: around.map((one) => one.options).filter(Boolean)};
  }

  /** What stops a test of a serial group, which needs the ones before it. */
  follows(around) {
    const groups = around.filter((one) => one.serial);
    const [group] = groups;
    const seen = group && group.seen++;
    if (groups.some((one) => one.serial === 'unknown')) return 'serial that is not written in the file';
    return seen ? 'goes on from what the test before it left' : undefined;
  }

  test(call, around) {
    const callback = this.functionOf(call.arguments.at(-1));
    const blocked = this.follows(around) ?? (callback ? undefined : 'a callback that is not written in the file');
    // The innermost one wins.
    const options = [...around.map((one) => one.options), call.arguments.length > 2 ? call.arguments[1] : undefined].filter(Boolean);
    return {node: call, title: [...around.map((one) => one.title), this.title(call)].join(' '), callback, blocked, around, options};
  }

  // What is written in the file, as nothing of it runs.

  /** The constant that `node` names. */
  constant(node) {
    const {compiler, ts} = this;
    const symbol = compiler.symbol(node);
    const declaration = symbol && !compiler.types.external(symbol) ? ts.declaration(symbol) : undefined;
    if (!declaration) return undefined;
    if (ts.isFunctionDeclaration(declaration)) return declaration;
    return ts.isVariableDeclaration(declaration) && this.isConstant(declaration) ? declaration.initializer : undefined;
  }

  isConstant({name, parent}) {
    return this.ts.isIdentifier(name) && !!(parent.flags & this.ts.NodeFlags.Const);
  }

  functionOf(node) {
    const {ts} = this;
    const bare = this.compiler.bare(node);
    if (ts.isIdentifier(bare)) {
      const from = this.constant(bare);
      // One that is only declared has no body.
      return from && (ts.isFunctionDeclaration(from) ? (from.body ? from : undefined) : this.functionOf(from));
    }
    return ts.isArrowFunction(bare) || ts.isFunctionExpression(bare) ? bare : undefined;
  }

  /** What `node` ends up being, through constants and the value of a loop. Nothing if it's undefined. */
  literal(node, loop) {
    const {compiler, ts} = this;
    const bare = compiler.bare(node);
    if (ts.isIdentifier(bare)) {
      if (bare.text === 'undefined') return undefined;
      const [declaration] = loop?.node.initializer.declarations ?? [];
      if (declaration && ts.isIdentifier(declaration.name) && compiler.symbol(bare) === compiler.symbol(declaration.name)) return this.literal(this.written(loop.node.expression)[loop.position], loop);
      const from = this.constant(bare);
      return from && !ts.isFunctionDeclaration(from) ? this.literal(from, loop) : bare;
    }
    if (ts.isPropertyAccessExpression(bare)) {
      const on = this.literal(bare.expression, loop);
      if (!on || !ts.isObjectLiteralExpression(on)) return bare;
      const field = this.fields(on, loop).get(bare.name.text);
      return field && this.literal(field, loop);
    }
    return bare;
  }

  /** The values written in a list. */
  written(node, loop) {
    const {ts} = this;
    const list = this.literal(node, loop);
    if (!list || !ts.isArrayLiteralExpression(list)) return undefined;
    return list.elements.some((one) => ts.isSpreadElement(one) || ts.isOmittedExpression(one)) ? undefined : list.elements;
  }

  /** The fields written in an object, where the last one of each name wins. */
  fields(node, loop) {
    const {ts} = this;
    const object = this.literal(node, loop);
    const unknown = () => new Review(node, 'options that are not written in the file', {call: 'options'});
    if (!object || !ts.isObjectLiteralExpression(object)) throw unknown();
    const fields = new Map();
    for (const property of object.properties) {
      if (ts.isSpreadAssignment(property)) for (const [name, field] of this.fields(property.expression, loop)) fields.set(name, field);
      else if (ts.isShorthandPropertyAssignment(property)) fields.set(property.name.text, property.name);
      else if (ts.isPropertyAssignment(property) && (ts.isIdentifier(property.name) || ts.isStringLiteralLike(property.name))) fields.set(property.name.text, property.initializer);
      else throw unknown();
    }
    return fields;
  }

  /** The options of a test and of the groups around it, from the outside in. */
  options({options, loop}) {
    const layers = [];
    for (const given of options) {
      this.compiler.guard(() => {
        const fields = this.fields(given, loop);
        for (const name of fields.keys()) if (!READ.has(name) && !INERT.has(name)) this.compiler.keep(new Review(given, `the option ${name}`, {call: `the option ${name}`}));
        layers.push(fields);
      });
    }
    return layers;
  }

  /** The platforms in the options of a test, or of the innermost group with some. */
  platforms(layers, loop) {
    const {compiler, ts} = this;
    let only = PLATFORMS;
    for (const fields of layers) {
      const node = fields.get('platforms');
      if (!node || !this.literal(node, loop)) continue;
      const names = this.written(node, loop)?.map((one) => this.literal(one, loop));
      if (!names?.every((one) => one && ts.isStringLiteralLike(one))) compiler.keep(new Review(node, 'platforms that are not written in the file', {call: 'platforms'}));
      else only = PLATFORMS.filter((one) => names.some(({text}) => text === one));
    }
    return only;
  }

  /** `#[ignore]` with its reason, when the options of a test or of a group around it skip it. */
  ignored(layers, loop) {
    const {compiler, ts} = this;
    let ignored = '';
    for (const fields of layers) {
      const node = fields.get('skip');
      const why = node && this.literal(node, loop);
      if (!why) continue;
      if (ts.isStringLiteralLike(why)) ignored = why.text ? `#[ignore = ${string(why.text)}]\n` : ignored;
      else if (why.kind === ts.SyntaxKind.TrueKeyword) ignored ||= '#[ignore]\n';
      else if (why.kind !== ts.SyntaxKind.FalseKeyword) compiler.keep(new Review(node, 'skip that is not written in the file', {call: 'skip'}));
    }
    return ignored;
  }

  /** The hooks after a test, the innermost first and the last one written before the others. */
  after(test) {
    const depth = ({around}) => around.length;
    return this.hooks.filter((hook) => hook.around.every((group) => test.around.includes(group))).reverse().sort((a, b) => depth(b) - depth(a));
  }

  compileTest(test) {
    const {compiler, ts} = this;
    const item = {
      source: test.title, name: test.name, declaration: test.node, module: this.module, ...compiler.at(test.node),
      errors: [], calls: [], dropped: [], structs: new Set(), uses: new Set(), data: new Set(), test: true, code: '', platforms: PLATFORMS
    };
    test.item = item;
    compiler.within(item, () => {
      for (const {node, around, reason, call, own} of this.before) if (own !== test && around.every((group) => test.around.includes(group))) compiler.keep(new Review(node, reason, {call}));
      if (test.blocked) compiler.keep(new Review(test.at ?? test.node, test.blocked, {call: test.blocked}));
      if (!test.callback) return;
      const layers = this.options(test);
      item.platforms = this.platforms(layers, test.loop);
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
      // From the last one: what a hook, or the test, removes is missed by a later hook that does more than clean.
      const after = [];
      for (const hook of this.after(test).reverse()) {
        const cleans = compiler.onlyCleans(hook.callback.body);
        if (cleans === 'session' || (cleans && !after.length)) compiler.drop(hook.callback, CLEAN);
        else after.unshift(hook);
      }
      item.goesOn = after.length > 0;
      let body = values + compiler.body(test.callback, t.none);
      if (after.length) {
        // Each one runs whatever became of the others, and the first failure is the test's.
        const steps = [body, ...after.map(({callback}) => compiler.body(callback, t.none))];
        const names = steps.map((_, index) => (index ? `after${index > 1 ? index : ''}_` : 'outcome'));
        const ran = steps.map((code, index) => `let ${names[index]} = ${compiler.use('attempt')}(async {\n${code}\n}).await;`);
        body = `${ran.join('\n')}\n${names[0]}${names.slice(1).map((name) => `.and(${name})`).join('')}.unwrap_or_else(|failure| failure.resume());`;
      }
      const source = `/// ${test.title.replace(/\s+/g, ' ')}\n/// ${item.file}:${item.line}.`;
      if (!item.platforms.length) compiler.keep(new Review(test.node, 'a test that runs on no platform'));
      const only = item.platforms.length < PLATFORMS.length ? `if !runs_on(crate::platform(), &[${item.platforms.map(platformOf).join(', ')}]) {\nreturn;\n}\n` : '';
      const mobile = /\bmobile\b/.test(unquoted(body)) ? 'let mobile = &session;\n' : '';
      item.code = `${source}\n#[laravel_test]\n${this.ignored(layers, test.loop)}async fn ${item.name}(app: TestApp) {\n${only}${given}let session = app.mobile(&crate::mobile_app()).await;\n${mobile}${body}\nsession.close().await;\n}`;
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
  const data = new Set([...items].flatMap((item) => [...unquoted(item.code).matchAll(/\b(\w+)::open\(\)/g)].map(([, name]) => name)));
  const module = (name, code, attribute = '') => {
    const bare = unquoted(code);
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
      const renamed = (field) => (serde.length ? `${snake(field.name) !== field.name ? `#[serde(rename = "${field.name}")]\n` : ''}${field.t.k === 'json' ? '#[serde(default)]\n' : ''}${struct.written && field.t.k === 'opt' ? '#[serde(skip_serializing_if = "Option::is_none")]\n' : ''}` : '');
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
