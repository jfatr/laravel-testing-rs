// Compiles the TypeScript of an `e2e` suite (tester.army, with `@e2e-dev/mobile`) to Rust that
// drives the app with `Mobile` of laravel-browser-rs. It only reads the suite: nothing of it runs.
//
// What it can't translate throws a `Review`, with the node it's about. A test is only generated
// when it and every helper it reaches translate whole.
import {relative} from 'node:path';
import {constant, duration, local, number, pascal, raw, regex as rustRegex, replacement, snake, string} from './names.mjs';
import * as t from './types.mjs';

/** The platforms a test runs on, as `e2e` names them. */
export const PLATFORMS = ['ios', 'android'];
export const platformOf = (name) => `Platform::${pascal(name)}`;

export class Review extends Error {
  constructor(node, reason, more = {}) {
    super(reason);
    Object.assign(this, {node, reason}, more);
  }
}

/** A call with other arguments. */
const withArguments = (call, args) => new Proxy(call, {
  get(target, name) {
    if (name === 'arguments') return args;
    const found = Reflect.get(target, name, target);
    return typeof found === 'function' ? found.bind(target) : found;
  }
});

const CLEAN = 'a test starts without the data that others made';
const CLOSED = 'a value of a helper in review';
const value = (code, type, own = 'own', more = {}) => ({code, t: type, own, ...more});

export class Compiler {
  constructor({ts, program, checker}, root, profile = {}) {
    Object.assign(this, {ts, program, checker, root, profile});
    this.types = new t.Types(ts, this.checker, profile.data);
    this.methods = new Map();
    this.items = new Map();
    this.stack = [];
  }

  // Where things are.

  file(node) {
    return relative(this.root, node.getSourceFile().fileName);
  }

  line(node) {
    const source = node.getSourceFile();
    return source.getLineAndCharacterOfPosition(node.getStart(source)).line + 1;
  }

  at(node) {
    return {file: this.file(node), line: this.line(node)};
  }

  symbol(node) {
    let symbol = this.ts.isShorthandPropertyAssignment(node.parent) && node.parent.name === node
      ? this.checker.getShorthandAssignmentValueSymbol(node.parent)
      : this.checker.getSymbolAtLocation(node);
    if (symbol && symbol.flags & this.ts.SymbolFlags.Alias) symbol = this.checker.getAliasedSymbol(symbol);
    return symbol;
  }

  typeAt(node, name) {
    return this.types.of(this.checker.getTypeAtLocation(node), name);
  }

  bare(node) {
    const {ts} = this;
    while (
      ts.isParenthesizedExpression(node) || ts.isAsExpression(node) || ts.isNonNullExpression(node) || ts.isSatisfiesExpression(node)
    ) node = node.expression;
    return node;
  }

  // Items: the functions, constants and state of the suite's modules, compiled when a test needs them.

  item(symbol, node) {
    const known = this.items.get(symbol);
    if (known) return known;
    const {ts} = this;
    const declaration = ts.declaration(symbol);
    const module = this.module(declaration);
    const item = {
      symbol, declaration, module, source: symbol.name, name: local(symbol.name), ...this.at(declaration),
      errors: [], calls: [], dropped: [], structs: new Set(), uses: new Set(), data: new Set(), code: ''
    };
    this.items.set(symbol, item);
    const initializer = ts.isVariableDeclaration(declaration) && declaration.initializer && this.bare(declaration.initializer);
    if (ts.isFunctionDeclaration(declaration)) item.function = declaration;
    else if (initializer && (ts.isArrowFunction(initializer) || ts.isFunctionExpression(initializer))) item.function = initializer;
    this.within(item, () => {
      const outside = item.function && !this.signature(item).mobileParameter && this.outside(declaration);
      if (outside) throw new Review(declaration, `${symbol.name} works outside of the app, with ${outside}`, {call: symbol.name, outside: true});
      if (item.function) this.functionItem(item);
      else if (initializer) this.constantItem(item, declaration, initializer);
      else throw new Review(node ?? declaration, `the value of ${symbol.name}`);
    });
    return item;
  }

  /** The module of Node that a function reaches, itself or through others of the suite. */
  outside(declaration) {
    this.reaching ??= new Map();
    if (this.reaching.has(declaration)) return this.reaching.get(declaration);
    this.reaching.set(declaration, undefined);
    const {ts} = this;
    let found;
    const visit = (node) => {
      if (found) return;
      if (ts.isIdentifier(node) && !(ts.isPropertyAccessExpression(node.parent) && node.parent.name === node)) {
        const symbol = this.symbol(node);
        const from = symbol?.declarations?.[0]?.path;
        const module = /\/@types\/node\/(.*)\.d\.ts$/.exec(from ?? '')?.[1];
        // Its globals, such as `process` and `setTimeout`, aren't imported.
        if (module && !['process', 'globals', 'timers', 'console'].includes(module)) found = `node:${module}`;
        else if (symbol && from && !this.types.external(symbol) && !this.types.data.includes(symbol.name)) {
          const other = ts.declaration(symbol);
          if (other !== declaration && ts.isFunctionDeclaration(other)) found = this.outside(other);
        }
      }
      ts.forEachChild(node, visit);
    };
    ts.forEachChild(declaration, visit);
    this.reaching.set(declaration, found);
    return found;
  }

  module(node) {
    return snake(this.file(node).replace(/\.ts$/, ''));
  }

  /** Compiles inside `item`, whose errors it keeps. */
  within(item, compile) {
    const before = {ctx: this.ctx};
    this.stack.push(item);
    this.ctx = {item, bindings: new Map(), frames: [], ret: t.none, mobile: false};
    try {
      this.guard(compile);
    } finally {
      this.stack.pop();
      this.ctx = before.ctx;
    }
  }

  guard(compile) {
    try {
      return compile();
    } catch (error) {
      this.keep(error);
      return undefined;
    }
  }

  keep(error) {
    if (typeof error === 'string') error = new Review(this.ctx.item.declaration, error);
    if (!(error instanceof Review)) throw error;
    const {reason, node, call, quiet, outside} = error;
    this.ctx.item.errors.push({...this.at(node), reason, ...(call && {call}), ...(quiet && {quiet}), ...(outside && {outside})});
  }

  drop(node, reason) {
    this.ctx.item.dropped.push({...this.at(node), reason});
  }

  use(name) {
    this.ctx.item.uses.add(name);
    return name;
  }

  /** The Rust type, noting the structs it needs. */
  spell(kind, type, node, lifetime) {
    const note = (of) => {
      if (of.k === 'struct') {
        this.ctx.item.structs.add(of);
        of.fields.forEach((field) => note(field.t));
      }
      if (of.k === 'fn') [...of.params, of.ret].forEach(note);
      if (of.k === 'tuple') of.of.forEach(note);
      else if (of.of) note(of.of);
    };
    try {
      const text = t[kind](type, lifetime);
      note(type);
      return text;
    } catch (reason) {
      if (typeof reason !== 'string') throw reason;
      throw new Review(node, reason);
    }
  }

  // Functions.

  /** What a function takes: its fixtures are one `mobile`, an object it takes apart is its fields. */
  signature(item) {
    if (item.signature) return item.signature;
    const {ts, checker} = this;
    const node = item.function;
    const declared = checker.getSignatureFromDeclaration(node);
    const title = pascal(item.source);
    const params = node.parameters.map((parameter) => {
      const type = checker.getTypeAtLocation(parameter);
      const named = ts.isIdentifier(parameter.name);
      if (named && parameter.name.text === 'platform') return {drop: true};
      const of = this.types.of(type, `${title}Options`);
      if (of.k === 'mobile' || of.k === 'platform') return {drop: true, mobile: true};
      const optional = !!(parameter.initializer || parameter.questionToken);
      if (!named) {
        if (of.k !== 'struct') throw new Review(parameter, `a parameter taken apart, of type ${of.text ?? of.k}`);
        return {
          fields: of.fields.map((field) => ({...field, element: this.elementOf(parameter.name, field.name)})),
          mobile: of.fixtures, optional
        };
      }
      const inner = of.k === 'opt' ? of.of : of;
      if (inner.k === 'fn') return {name: parameter.name.text, node: parameter, t: inner, initializer: parameter.initializer, optional};
      return {
        name: parameter.name.text, node: parameter, initializer: parameter.initializer, optional,
        t: optional ? t.opt(of) : of
      };
    });
    const ret = declared.getReturnType();
    const async = this.types.isPromise(ret);
    item.signature = {
      params, async,
      mobile: async || params.some((parameter) => parameter.mobile),
      mobileParameter: params.some((parameter) => parameter.mobile || (parameter.t && t.borrows(parameter.t))),
      ret: this.types.of(this.types.awaited(ret), `${title}Result`)
    };
    return item.signature;
  }

  elementOf(pattern, name) {
    return pattern.elements.find((element) => (element.propertyName ?? element.name).getText() === name);
  }

  functionItem(item) {
    const signature = this.signature(item);
    const {ctx} = this;
    ctx.ret = signature.ret;
    const lifetime = t.borrows(signature.ret) ? "'a" : undefined;
    const taken = [];
    const prologue = [];
    for (const parameter of signature.params) {
      if (parameter.drop) continue;
      for (const field of parameter.fields ?? [parameter]) {
        const name = local(field.name);
        const type = field.t;
        const mutable = type.k === 'fn' && !type.async && type.ret.k === 'void' ? 'mut ' : '';
        taken.push(`${mutable}${name}: ${this.spell('parameter', type, item.function, lifetime)}`);
        const target = parameter.fields ? field.element?.name : field.node.name;
        if (!target) continue;
        if (!this.ts.isIdentifier(target)) throw new Review(target, 'an object taken apart inside another');
        const binding = {name: local(target.text), t: type, own: 'ref', parameter: true};
        const initializer = parameter.fields ? field.element.initializer : field.initializer;
        if (binding.name !== name) prologue.push(`let ${binding.name} = ${name};`);
        if (type.k === 'pattern') {
          prologue.push(`let ${binding.name}: TextPattern = ${binding.name}.into();`);
          binding.own = 'place';
        } else if (initializer && type.k === 'opt' && !this.isEmptyObject(initializer)) {
          const inside = this.expression(initializer, type.of);
          binding.t = type.of;
          prologue.push(`let ${binding.name} = ${binding.name}.unwrap_or(${this.borrowed(inside)});`);
        } else if (initializer && type.k === 'opt') {
          binding.t = type.of;
          prologue.push(`let ${binding.name} = &${binding.name}.cloned().unwrap_or_default();`);
        }
        ctx.bindings.set(this.symbol(target), binding);
      }
    }
    const body = this.body(item.function, signature.ret);
    const generics = [lifetime, signature.mobile && 'S'].filter(Boolean).join(', ');
    const self = signature.mobile ? [`${ctx.mobile ? '' : '_'}mobile: &${lifetime ? "'a " : ''}Mobile<S>`] : [];
    let ret = '';
    if (signature.ret.k !== 'void' && signature.ret.k !== 'fn') ret = ` -> ${this.spell('owned', signature.ret, item.function, lifetime)}`;
    if (signature.ret.k === 'fn') {
      const inner = signature.ret;
      ret = ` -> impl ${inner.async ? 'AsyncFn' : 'Fn'}()${inner.ret.k === 'void' ? '' : ` -> ${t.owned(inner.ret)}`}`;
    }
    item.code = `${this.documentation(item.declaration)}pub(crate) ${signature.async ? 'async ' : ''}fn ${item.name}${generics && `<${generics}>`}(${[...self, ...taken].join(', ')})${ret} {\n${prologue.join('\n')}\n${body}\n}`;
  }

  isEmptyObject(node) {
    return this.ts.isObjectLiteralExpression(node) && !node.properties.length;
  }

  documentation(node) {
    return `/// \`${node.name?.getText() ?? 'default'}\` of ${this.file(node)}:${this.line(node)}.\n`;
  }

  /** The body of a function, whose last value needs no `return`. */
  body(node, ret) {
    const {ts, ctx} = this;
    const before = {ret: ctx.ret, frames: ctx.frames};
    ctx.ret = ret;
    ctx.frames = [];
    try {
      if (!ts.isBlock(node.body)) {
        const inside = this.settled(this.expression(node.body, ret));
        return ret.k === 'void' ? `${inside.code};` : this.returned(inside, ret, node.body);
      }
      const statements = [...node.body.statements];
      const last = statements.at(-1);
      if (last && ts.isReturnStatement(last) && last.expression && ret.k !== 'void') {
        const code = this.statements(statements.slice(0, -1));
        const tail = this.guard(() => this.returned(this.settled(this.expression(last.expression, ret)), ret, last.expression));
        return `${code}\n${tail}`;
      }
      return this.statements(statements);
    } finally {
      Object.assign(ctx, before);
    }
  }

  // Constants and state.

  constantItem(item, declaration, initializer) {
    const {ts} = this;
    const list = declaration.parent;
    const type = this.typeAt(declaration, pascal(item.source));
    item.name = constant(item.source);
    if (!(list.flags & ts.NodeFlags.Const)) return this.stateItem(item, initializer, type);
    if (ts.isNewExpression(initializer) && initializer.expression.getText() === 'Map') return this.mapItem(item, initializer);
    if (ts.isObjectLiteralExpression(initializer) && this.tableItem(item, initializer)) return;
    const inside = this.expression(initializer);
    item.value = {t: inside.t};
    const documented = this.documentation(declaration);
    const literal = ts.isStringLiteralLike(initializer) || inside.constant;
    if (literal && inside.t.k === 'str') {
      item.code = `${documented}pub(crate) const ${item.name}: &str = ${inside.code};`;
      item.value.own = 'ref';
    } else if (inside.t.k === 'num' && inside.constant) {
      item.code = `${documented}pub(crate) const ${item.name}: f64 = ${inside.code};`;
    } else if (inside.elements === 'str') {
      item.code = `${documented}pub(crate) const ${item.name}: [&str; ${inside.length}] = ${inside.code};`;
      item.value.elements = 'str';
    } else if (inside.t.k === 'vec' && inside.constant) {
      item.code = `${documented}pub(crate) const ${item.name}: [f64; ${inside.length}] = ${inside.code};`;
      item.value.elements = 'num';
    } else {
      item.name = local(item.source);
      item.value.call = true;
      const type = this.spell('owned', inside.t, initializer);
      let code = this.coerced(inside, inside.t, initializer);
      // A module works its constants out once: a name made from the clock is the same in the whole test.
      if (item.calls.some((call) => call.item.function) || /\b(now|today)\(/.test(code)) code = `thread_local! {\nstatic VALUE: ${type} = ${code};\n}\nVALUE.with(Clone::clone)`;
      item.code = `${documented}pub(crate) fn ${item.name}() -> ${type} {\n${code}\n}`;
    }
  }

  /** An object of plain texts or numbers, looked up by name. */
  tableItem(item, node) {
    const {ts} = this;
    const entries = node.properties.map((property) => {
      if (!ts.isPropertyAssignment(property)) throw new Review(property, 'an object of constants');
      const type = this.typeAt(property.initializer).k;
      return [property.name.text, type === 'str' || type === 'num' ? this.expression(property.initializer) : value('', t.none)];
    });
    const [first] = entries;
    if (!first || entries.some(([, entry]) => entry.t.k !== first[1].t.k || entry.own === 'own' || !['str', 'num'].includes(entry.t.k)))
      return false;
    item.name = local(item.source);
    item.table = new Map(entries);
    const type = first[1].t.k === 'num' ? 'f64' : first[1].own === 'ref' ? "&'static str" : 'String';
    const arms = entries.map(([name, entry]) => `${string(name)} => ${entry.code},`).join('\n');
    item.value = {t: first[1].t, own: first[1].own};
    item.code = `${this.documentation(item.declaration)}pub(crate) fn ${item.name}(name: &str) -> ${type} {\nmatch name {\n${arms}\nother => panic!("${item.source} has no {other}"),\n}\n}`;
    return true;
  }

  /** A `let` of a module. Each test has its own, as it starts with everything clean. */
  stateItem(item, initializer, type) {
    if (type.k === 'opt' || type.k === 'unknown') throw new Review(item.declaration, `the state ${item.source} that tests share`);
    const inside = this.expression(initializer, type);
    const cell = t.copies(type) ? 'Cell' : 'RefCell';
    item.state = {t: type, cell};
    item.code = `thread_local! {\n${this.documentation(item.declaration)}pub(crate) static ${item.name}: std::cell::${cell}<${this.spell('owned', type, initializer)}> = std::cell::${cell}::new(${this.coerced(inside, type, initializer)});\n}`;
  }

  mapItem(item, node) {
    const [from, to] = this.checker.getTypeArguments(this.checker.getTypeAtLocation(node)).map((type) => this.types.of(type));
    if (node.arguments?.length || from.k !== 'str') throw new Review(node, 'a Map with values');
    item.map = to;
    item.code = `thread_local! {\n${this.documentation(item.declaration)}pub(crate) static ${item.name}: std::cell::RefCell<std::collections::HashMap<String, ${this.spell('owned', to, node)}>> = std::cell::RefCell::default();\n}`;
  }

  // Statements.

  statements(list) {
    return list.map((node) => this.guard(() => this.statement(node)) ?? '').filter(Boolean).join('\n');
  }

  block(node) {
    return this.statements(this.ts.isBlock(node) ? node.statements : [node]);
  }

  statement(node) {
    const {ts} = this;
    if (ts.isExpressionStatement(node)) return this.effect(node.expression);
    if (ts.isVariableStatement(node)) return node.declarationList.declarations.map((one) => this.declare(one, node.declarationList)).filter(Boolean).join('\n');
    if (ts.isIfStatement(node)) return this.if(node);
    if (ts.isTryStatement(node)) return this.try(node);
    if (ts.isForOfStatement(node)) return this.forOf(node);
    if (ts.isForStatement(node)) return this.for(node);
    if (ts.isWhileStatement(node)) {
      const condition = this.condition(node.expression);
      if (condition.fixed !== undefined) throw new Review(node, 'a loop without a condition');
      return `while ${condition.code} {\n${this.loop(node.statement)}\n}`;
    }
    if (ts.isReturnStatement(node)) {
      if (!node.expression) return this.leave('return');
      const inside = this.settled(this.expression(node.expression, this.ctx.ret));
      if (this.ctx.ret.k === 'void') return `${inside.code};\n${this.leave('return')}`;
      return this.leave('return', this.returned(inside, this.ctx.ret, node.expression));
    }
    if (ts.isBreakStatement(node) && !node.label) return this.leave('break');
    if (ts.isContinueStatement(node) && !node.label) return this.leave('continue');
    if (ts.isThrowStatement(node)) return `${this.throw(node.expression)};`;
    if (ts.isBlock(node)) return `{\n${this.block(node)}\n}`;
    throw new Review(node, `${ts.SyntaxKind[node.kind]}`);
  }

  loop(node) {
    this.ctx.frames.push({k: 'loop'});
    try {
      return this.block(node);
    } finally {
      this.ctx.frames.pop();
    }
  }

  /** Leaves a function or a loop, through the `try` blocks around. */
  leave(how, code = '') {
    const {frames} = this.ctx;
    for (let i = frames.length - 1; i >= 0; i--) {
      if (frames[i].k === 'try') {
        frames[i].flows.add(how);
        this.use('Flow');
        const flow = how === 'return' ? `Flow::Return(${code || '()'})` : `Flow::${pascal(how)}`;
        return `return ${flow};`;
      }
      if (how !== 'return') break;
    }
    return `${how}${code && ` ${code}`};`;
  }

  if(node) {
    if (this.isInstallGuard(node)) {
      this.drop(node, 'the app is already installed: each test starts with it new');
      return '';
    }
    const condition = this.condition(node.expression);
    if (condition.fixed !== undefined) {
      const [taken, left] = condition.fixed ? [node.thenStatement, node.elseStatement] : [node.elseStatement, node.thenStatement];
      if (left) this.drop(left, condition.why ?? 'never runs');
      return taken ? this.ts.isBlock(taken) && taken.statements.some((one) => this.ts.isVariableStatement(one)) ? `{\n${this.block(taken)}\n}` : this.block(taken) : '';
    }
    const other = node.elseStatement;
    const otherwise = other ? (this.ts.isIfStatement(other) ? ` else ${this.if(other) || '{}'}` : ` else {\n${this.block(other)}\n}`) : '';
    return `if ${condition.code} {\n${this.block(node.thenStatement)}\n}${otherwise}`;
  }

  /** `if (!installed) { await device.installApp(); installed = true; }` */
  isInstallGuard(node) {
    const {ts} = this;
    if (node.elseStatement || !ts.isBlock(node.thenStatement)) return false;
    let installs = false;
    return node.thenStatement.statements.every((one) => {
      if (!ts.isExpressionStatement(one)) return false;
      if (/\bdevice\.installApp\(\)$/.test(one.expression.getText())) return (installs = true);
      return ts.isBinaryExpression(one.expression) && one.expression.right.kind === ts.SyntaxKind.TrueKeyword;
    }) && installs;
  }

  try(node, inside = false) {
    if (node.finallyBlock && !inside) return this.finally(node);
    const {ts} = this;
    const statements = [...node.tryBlock.statements];
    const last = statements.at(-1);
    const simple = last && (ts.isBreakStatement(last) || ts.isContinueStatement(last) ||
      (ts.isReturnStatement(last) && (!last.expression || ts.isLiteralExpression(last.expression) || /^(true|false|null)$/.test(last.expression.getText()))));
    const before = {errors: this.ctx.item.errors.length, dropped: this.ctx.item.dropped.length};
    if (simple) {
      // Leaves only at the end: what leaves can stay outside of the step.
      const tried = this.tried(() => this.statements(statements.slice(0, -1)));
      if (!tried.flows.size) {
        const leave = this.statement(last);
        const {code, name} = this.catch(node.catchClause);
        if (!code) return `if ${tried.step}.await.is_ok() {\n${leave}\n}`;
        return `match ${tried.step}.await {\nOk(()) => {\n${leave}\n}\nErr(${name ?? '_'}) => {\n${code}\n}\n}`;
      }
      this.ctx.item.errors.length = before.errors;
      this.ctx.item.dropped.length = before.dropped;
    }
    const tried = this.tried(() => this.statements(statements));
    const {code, name} = this.catch(node.catchClause);
    if (tried.flows.size) return `match ${tried.step}.await {\n${this.flows(tried.flows)}\nErr(${name ?? '_'}) => {\n${code}\n}\n}`;
    if (!code) return `let _ = ${tried.step}.await;`;
    return name ? `if let Err(${name}) = ${tried.step}.await {\n${code}\n}` : `if ${tried.step}.await.is_err() {\n${code}\n}`;
  }

  finally(node) {
    const cleans = this.onlyCleans(node.finallyBlock);
    if (cleans === 'session' || (cleans && this.endsTest(node))) {
      this.drop(node.finallyBlock, CLEAN);
      const names = new Set([...this.ctx.bindings.values()].map((one) => one.name));
      const code = node.catchClause ? this.try(node, true) : this.statements(node.tryBlock.statements);
      const hides = node.tryBlock.statements.some((one) => this.ts.isVariableStatement(one) &&
        one.declarationList.declarations.some(({name}) => this.ts.isIdentifier(name) && names.has(local(name.text))));
      return hides ? `{\n${code}\n}` : code;
    }
    const tried = this.tried(() => node.catchClause ? this.try(node, true) : this.statements(node.tryBlock.statements));
    const after = this.block(node.finallyBlock);
    const flows = tried.flows.size ? this.flows(tried.flows) : 'Ok(()) => {}';
    return `let outcome = ${tried.step}.await;\n${after}\nmatch outcome {\n${flows}\nErr(failure) => failure.resume(),\n}`;
  }

  /** Whether nothing of the test comes after `node`, so what it removes is not missed. */
  endsTest(node) {
    const {ts} = this;
    for (let one = node; ; one = one.parent) {
      const {parent} = one;
      if (ts.isBlock(parent) && parent.statements.at(-1) !== one) return false;
      if (ts.isArrowFunction(parent) || ts.isFunctionExpression(parent)) return ts.isCallExpression(parent.parent) && parent.parent.expression.getText() === 'test';
      if (!(ts.isBlock(parent) || ts.isTryStatement(parent) || ts.isIfStatement(parent)) || parent.finallyBlock === one) return false;
    }
  }

  /**
   * Whether all that `node` does is to call the API, as when it removes what the test made: `data`, or
   * `session` if it only closes it.
   */
  onlyCleans(node) {
    const {ts} = this;
    let cleans;
    const visit = (one) => {
      if (ts.isCallExpression(one)) {
        const callee = this.bare(one.expression);
        if (ts.isIdentifier(callee)) {
          if (this.types.data.includes(callee.text)) cleans = this.typeAt(one).k === 'data' ? cleans ?? 'session' : 'data';
          else if (!this.profile.clean_start?.includes(callee.text)) return true;
          else cleans ??= 'session';
        } else if (!ts.isPropertyAccessExpression(callee)) return true;
        else if (callee.name.text !== 'catch') {
          const on = this.typeAt(callee.expression).k;
          if (on === 'data') cleans = callee.name.text === 'close' ? cleans ?? 'session' : 'data';
          else if (!['str', 'num', 'vec', 'opt'].includes(on)) return true;
        }
      }
      return ts.forEachChild(one, visit);
    };
    return visit(node) ? undefined : cleans;
  }

  tried(compile) {
    const frame = {k: 'try', flows: new Set()};
    this.ctx.frames.push(frame);
    let code;
    try {
      code = compile();
    } finally {
      this.ctx.frames.pop();
    }
    const {flows} = frame;
    code = code.replace(/return (Flow::Return\([^\n]*\));$/, '$1');
    const next = flows.size && !/(^|\n)Flow::Return\([^\n]*\)$/.test(code) ? `\n${flows.has('return') ? 'Flow::Next' : 'Flow::<()>::Next'}` : '';
    return {flows, step: `${this.use('attempt')}(async {\n${code}${next}\n})`};
  }

  flows(flows) {
    const arms = [...flows].map((how) =>
      how === 'return'
        ? this.ctx.ret.k === 'void' ? `Ok(Flow::Return(())) => {\n${this.leave(how)}\n}` : `Ok(Flow::Return(value)) => {\n${this.leave(how, 'value')}\n}`
        : `Ok(Flow::${pascal(how)}) => {\n${this.leave(how)}\n}`
    );
    return `${arms.join('\n')}\nOk(_) => {}`;
  }

  catch(clause) {
    const variable = clause.variableDeclaration?.name;
    let name;
    if (variable) {
      name = local(variable.getText());
      this.ctx.bindings.set(this.symbol(variable), {name, t: t.failure, own: 'place'});
    }
    const code = this.block(clause.block);
    return {code, name: name && new RegExp(`\\b${name}\\b`).test(code) ? name : undefined};
  }

  throw(node) {
    const {ts} = this;
    const bare = this.bare(node);
    if (ts.isNewExpression(bare) && bare.expression.getText() === 'Error') {
      const message = this.expression(bare.arguments[0]);
      return message.format ? `panic!(${message.format})` : message.own === 'ref' && message.constant ? `panic!("{}", ${message.code})` : `panic!("{}", ${message.code})`;
    }
    const failed = this.expression(bare);
    if (failed.t.k !== 'failure') throw new Review(node, 'throwing something that is not an error');
    return `${failed.code}.resume()`;
  }

  forOf(node) {
    const {ts, ctx} = this;
    const [declaration] = node.initializer.declarations;
    const bare = this.bare(node.expression);
    if (ts.isCallExpression(bare) && ts.isPropertyAccessExpression(bare.expression) && bare.expression.name.text === 'entries') {
      const list = this.expression(bare.expression.expression);
      const [index, one] = declaration.name.elements.map((element) => element.name);
      if (list.t.k !== 'vec' || !one) throw new Review(node, 'a loop over entries');
      ctx.bindings.set(this.symbol(index), {name: local(index.text), t: t.num, own: 'copy', int: true});
      ctx.bindings.set(this.symbol(one), {name: local(one.text), t: list.t.of, own: 'ref'});
      return `for (${local(index.text)}, ${local(one.text)}) in ${this.atom(list)}.iter().enumerate() {\n${this.loop(node.statement)}\n}`;
    }
    const list = this.expression(node.expression);
    if (list.t.k === 'str' && ts.isIdentifier(declaration.name)) {
      const name = local(declaration.name.text);
      ctx.bindings.set(this.symbol(declaration.name), {name, t: t.str, own: 'place'});
      return `for ${name} in ${this.atom(list)}.chars().map(String::from) {\n${this.loop(node.statement)}\n}`;
    }
    if (list.t.k !== 'vec') throw new Review(node, `a loop over ${list.t.text ?? list.t.k}`);
    const literal = !(list.variable && list.elements !== 'str') && (list.elements || list.own === 'own');
    const one = {t: list.t.of, own: list.elements === 'str' || !literal ? 'ref' : 'place'};
    if (t.copies(one.t)) one.own = literal ? 'place' : 'ref';
    let target;
    if (ts.isIdentifier(declaration.name)) {
      target = local(declaration.name.text);
      ctx.bindings.set(this.symbol(declaration.name), {name: target, ...one, ...(t.copies(one.t) && {own: 'copy'})});
      if (t.copies(one.t) && !literal) target = `&${target}`;
    } else throw new Review(declaration, 'a loop that takes its values apart');
    return `for ${target} in ${literal || list.own === 'ref' ? list.code : `&${list.code}`} {\n${this.loop(node.statement)}\n}`;
  }

  /** The value a loop that makes tests gives to one of them. */
  valueOfLoop({node, position}) {
    const list = this.expression(node.expression);
    const [declaration] = node.initializer.declarations;
    if (list.t.k !== 'vec' || !this.ts.isIdentifier(declaration.name)) throw new Review(node, 'tests made in a loop');
    const name = local(declaration.name.text);
    this.ctx.bindings.set(this.symbol(declaration.name), {name, t: list.t.of, own: list.elements === 'str' ? 'copy' : 'place'});
    return `let ${name} = ${this.atom(list)}[${position}]${list.elements === 'str' ? '' : '.clone()'};\n`;
  }

  /** `for (let i = a; i < b && more; i++)` */
  for(node) {
    const {ts, ctx} = this;
    const declaration = node.initializer?.declarations?.[0];
    const step = node.incrementor;
    const counts = step && (ts.isPostfixUnaryExpression(step) || ts.isPrefixUnaryExpression(step)) && step.operator === ts.SyntaxKind.PlusPlusToken;
    if (!declaration || !counts || step.operand.getText() !== declaration.name.getText()) throw new Review(node, 'a loop that does not count up by one');
    const symbol = this.symbol(declaration.name);
    if (this.isAssigned(symbol, node.statement)) throw new Review(node, 'a loop that changes its own counter');
    const start = declaration.initializer.getText().replace(/_/g, '');
    if (!/^\d+$/.test(start)) throw new Review(node, 'a loop that does not start at a number');
    const name = local(declaration.name.text);
    let limit = node.condition;
    let more;
    if (limit && ts.isBinaryExpression(limit) && limit.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) [limit, more] = [limit.left, limit.right];
    let range = `${start}..`;
    if (limit) {
      const kinds = {[ts.SyntaxKind.LessThanToken]: '..', [ts.SyntaxKind.LessThanEqualsToken]: '..='};
      const dots = ts.isBinaryExpression(limit) && kinds[limit.operatorToken.kind];
      if (!dots || limit.left.getText() !== declaration.name.getText()) throw new Review(node, 'a loop with another condition');
      const to = this.expression(limit.right);
      range = `${start}${dots}${/^\d+\.0$/.test(to.code) ? to.code.slice(0, -2) : `${this.atom(to)} as i32`}`;
    }
    ctx.bindings.set(symbol, {name, t: t.num, own: 'copy', int: true});
    const stop = more ? this.condition(more) : undefined;
    const guard = stop ? `if !(${stop.code}) {\nbreak;\n}\n` : '';
    const body = guard + this.loop(node.statement);
    const used = new RegExp(`\\b${name}\\b`).test(body);
    const typed = /^\d+\.\.=?\d*$/.test(range) && used ? range.replace(/^(\d+)/, '$1_i32') : range;
    const end = limit || /\bbreak;/.test(body) ? '' : '\nunreachable!()';
    return `for ${used ? name : '_'} in ${typed} {\n${body}\n}${end}`;
  }

  isAssigned(symbol, root) {
    const {ts} = this;
    let found = false;
    const visit = (node) => {
      if (found) return;
      const target = ts.isBinaryExpression(node) && node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment && node.operatorToken.kind <= ts.SyntaxKind.LastAssignment
        ? node.left
        : (ts.isPostfixUnaryExpression(node) || ts.isPrefixUnaryExpression(node)) && [ts.SyntaxKind.PlusPlusToken, ts.SyntaxKind.MinusMinusToken].includes(node.operator) ? node.operand : undefined;
      if (target && ts.isIdentifier(target) && this.symbol(target) === symbol) found = true;
      else if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === 'push' && ts.isIdentifier(node.expression.expression) && this.symbol(node.expression.expression) === symbol) found = true;
      else ts.forEachChild(node, visit);
    };
    visit(root);
    return found;
  }

  declare(node, list) {
    const {ts, ctx} = this;
    const constant = !!(list.flags & ts.NodeFlags.Const);
    if (!ts.isIdentifier(node.name)) {
      try {
        return this.takeApart(node);
      } catch (error) {
        this.close(node.name);
        throw error;
      }
    }
    const symbol = this.symbol(node.name);
    const name = local(node.name.text);
    try {
      const declared = node.type || !constant ? this.typeAt(node.name, pascal(node.name.text)) : undefined;
      const initializer = node.initializer && this.bare(node.initializer);
      if (initializer && (ts.isArrowFunction(initializer) || ts.isFunctionExpression(initializer))) {
        const closure = this.closure(initializer);
        ctx.bindings.set(symbol, {name, t: closure.t, own: 'place', closure: true});
        return `let ${closure.mutates ? 'mut ' : ''}${name} = ${closure.code};`;
      }
      const mutable = !constant && this.isAssigned(symbol, this.scopeOf(node));
      if (!initializer) {
        ctx.bindings.set(symbol, {name, t: declared, own: 'place'});
        return `let mut ${name}: ${this.spell('owned', declared, node)} = ${declared.k === 'opt' ? 'None' : 'Default::default()'};`;
      }
      if (declared?.k === 'mobile' || this.typeAt(node.name).k === 'mobile') {
        ctx.bindings.set(symbol, {name, t: t.mobile, own: 'ref'});
        return '';
      }
      const inside = this.settled(this.expression(initializer, declared));
      if (constant && !(declared && declared.k !== inside.t.k)) {
        const reference = inside.own === 'ref' && !['loc'].includes(inside.t.k);
        const own = t.copies(inside.t) ? 'copy' : reference ? 'ref' : 'place';
        const code = reference ? inside.code : this.own(inside);
        if (inside.t.k === 'unknown') throw new Review(node, `a value of type ${inside.t.text}`);
        this.spell('owned', inside.t, node);
        ctx.bindings.set(symbol, {name, t: inside.t, own, int: inside.int, elements: inside.elements});
        const grows = inside.t.k === 'vec' && this.isAssigned(symbol, this.scopeOf(node));
        return `let ${grows ? 'mut ' : ''}${name} = ${code};`;
      }
      if (declared.k === 'unknown') throw new Review(node, `a value of type ${declared.text}`);
      ctx.bindings.set(symbol, {name, t: declared, own: t.copies(declared) ? 'copy' : 'place'});
      return `let ${mutable ? 'mut ' : ''}${name}: ${this.spell('owned', declared, node)} = ${this.coerced(inside, declared, initializer)};`;
    } catch (error) {
      ctx.bindings.set(symbol, {name, t: t.unknown, closed: true});
      throw error;
    }
  }

  scopeOf(node) {
    let scope = node;
    while (scope.parent && !this.ts.isFunctionLike(scope)) scope = scope.parent;
    return scope;
  }

  /** After a declaration that failed, so that using what it declares isn't one more failure. */
  close(pattern) {
    for (const element of pattern.elements) {
      if (!element.name) continue;
      if (this.ts.isIdentifier(element.name)) this.ctx.bindings.set(this.symbol(element.name), {name: '_', t: t.unknown, closed: true});
      else this.close(element.name);
    }
  }

  takeApart(node) {
    const {ts, ctx} = this;
    const {name: pattern, initializer} = node;
    const type = this.typeAt(initializer);
    if (type.k === 'mobile') return '';
    const inside = this.settled(this.expression(initializer));
    if (ts.isArrayBindingPattern(pattern)) {
      if (inside.t.k !== 'vec' && inside.t.k !== 'tuple') throw new Review(node, `taking apart ${inside.t.text ?? inside.t.k}`);
      const list = local(pattern.elements.map((element) => element.name?.getText() ?? '').join('_'));
      const lines = pattern.elements.map((element, index) => {
        const of = inside.t.k === 'vec' ? inside.t.of : inside.t.of[index];
        const name = local(element.name.getText());
        ctx.bindings.set(this.symbol(element.name), {name, t: of, own: t.copies(of) ? 'copy' : 'place'});
        return inside.t.k === 'vec'
          ? `let ${name} = ${list}.${index ? `get(${index})` : 'first()'}.cloned().unwrap_or_default();`
          : `let ${name} = ${list}.${index}.clone();`;
      });
      return [`let ${list} = ${this.own(inside)};`, ...lines].join('\n');
    }
    const {account} = t;
    if (inside.t.k === account.k) inside.t = {k: 'struct', fields: ['username', 'password'].map((name) => ({name, t: t.str}))};
    if (inside.t.k !== 'struct') throw new Review(node, `taking apart ${inside.t.text ?? inside.t.k}`);
    const simple = /^[a-z_\d]+$/.test(inside.code);
    const from = simple ? inside.code : local(pattern.elements.map((element) => element.name.getText()).join('_'));
    const lines = simple ? [] : [`let ${from} = ${this.own(inside)};`];
    const taken = new Set();
    for (const element of pattern.elements) {
      const symbol = this.symbol(element.name);
      if (element.dotDotDotToken) {
        const fields = inside.t.fields.filter((field) => !taken.has(field.name));
        ctx.bindings.set(symbol, {name: from, t: {...inside.t, fields}, own: 'place'});
        continue;
      }
      const source = (element.propertyName ?? element.name).getText();
      const field = inside.t.fields.find((one) => one.name === source);
      taken.add(source);
      if (!field) {
        if (this.typeAt(element.name).k === 'mobile' || source === 'platform') continue;
        throw new Review(element, `the field ${source}`);
      }
      const name = local(element.name.getText());
      let code = `${from}.${snake(source)}${t.copies(field.t) ? '' : '.clone()'}`;
      let of = field.t;
      if (element.initializer) {
        of = of.k === 'opt' ? of.of : of;
        code += `.unwrap_or(${this.own(this.expression(element.initializer, of))})`;
      }
      ctx.bindings.set(symbol, {name, t: of, own: t.copies(of) ? 'copy' : 'place'});
      lines.push(`let ${name} = ${code};`);
    }
    return lines.join('\n');
  }

  /** An expression for what it does. */
  effect(node) {
    const {ts} = this;
    const bare = this.bare(node);
    if (ts.isBinaryExpression(bare) && bare.operatorToken.kind === ts.SyntaxKind.EqualsToken) return this.assign(bare);
    if (ts.isBinaryExpression(bare) && bare.operatorToken.kind === ts.SyntaxKind.PlusEqualsToken) {
      const target = this.expression(bare.left);
      const more = this.expression(bare.right);
      return target.t.k === 'num' ? `${target.code} += ${this.float(more)};` : `${target.code}.push_str(${this.borrowed(more)});`;
    }
    const inner = ts.isAwaitExpression(bare) ? this.bare(bare.expression) : bare;
    if (ts.isCallExpression(inner) && ts.isIdentifier(inner.expression) && this.profile.clean_start?.includes(inner.expression.text)) {
      this.drop(node, `${inner.expression.text}: a test starts without what it removes`);
      return '';
    }
    const last = inner.arguments?.at?.(-1);
    if (last && ts.isConditionalExpression(last) && last.whenFalse.getText() === 'undefined') {
      // Options that are there or not: two calls.
      const condition = this.condition(last.condition);
      const call = (more) => this.effect(withArguments(inner, [...inner.arguments.slice(0, -1), ...more]));
      return `if ${condition.code} {\n${call([last.whenTrue])}\n} else {\n${call([])}\n}`;
    }
    const inside = this.settled(this.expression(bare));
    if (!inside.code) return '';
    if (inside.t.k === 'loc') return `let _ = ${inside.code};`;
    return /^let _ = /.test(inside.code) || inside.code.endsWith('}') && /^(if|match) /.test(inside.code) ? `${inside.code}${inside.code.endsWith('}') ? '' : ';'}` : `${inside.code};`;
  }

  assign(node) {
    const {ts, ctx} = this;
    if (!ts.isIdentifier(node.left)) throw new Review(node, 'a change inside an object');
    const symbol = this.symbol(node.left);
    const binding = ctx.bindings.get(symbol);
    if (binding) {
      if (binding.closed) throw new Review(node, CLOSED, {quiet: true});
      const inside = this.settled(this.expression(node.right, binding.t));
      return `${binding.name} = ${this.coerced(inside, binding.t, node.right)};`;
    }
    const item = this.reference(symbol, node);
    if (!item.state) throw new Review(node, `a change to ${node.left.text}`);
    return `${this.path(item)}.set(${this.coerced(this.expression(node.right, item.state.t), item.state.t, node.right)});`;
  }

  /** How this module names an item of another. */
  path(item) {
    return item.module === this.ctx.item.module ? `${item.value?.call ? 'self::' : ''}${item.name}` : `super::${item.module}::${item.name}`;
  }

  /** What another module or function of the suite declares. */
  reference(symbol, node) {
    const item = this.item(symbol, node);
    this.ctx.item.calls.push({...this.at(node), item, name: symbol.name});
    return item;
  }

  // Values.

  /** What to call an object that has no name. */
  title() {
    const {item} = this.ctx;
    return item.test ? 'Case' : pascal(item.source);
  }

  /** Waits for what an async function gives. */
  settled(inside) {
    return inside.async ? {...inside, code: `${inside.code}.await`, async: false} : inside;
  }

  atom(inside) {
    return inside.loose ? `(${inside.code})` : inside.code;
  }

  float(inside) {
    if (inside.t.k !== 'num') throw 'a number made from something else';
    return inside.int ? `(${inside.code} as f64)` : inside.code;
  }

  own(inside) {
    if (inside.t.k === 'num') return this.float(inside);
    if (t.copies(inside.t) || inside.own === 'own') return inside.code;
    if (inside.elements) return inside.code;
    if (inside.own === 'ref' && inside.t.k === 'str') return `${this.atom(inside)}.to_owned()`;
    if (inside.own === 'ref' && inside.t.k === 'opt' && inside.t.of.k === 'str') return `${this.atom(inside)}.map(str::to_owned)`;
    if (inside.own === 'ref' && inside.t.k === 'opt') return `${this.atom(inside)}.cloned()`;
    if (inside.own === 'ref' && inside.t.k === 'vec') return `${this.atom(inside)}.to_vec()`;
    return `${this.atom(inside)}.clone()`;
  }

  borrowed(inside) {
    if (inside.t.k === 'num') return this.float(inside);
    if (t.copies(inside.t) || inside.own === 'ref') return inside.code;
    if (inside.t.k === 'opt') return `${this.atom(inside)}${inside.t.of.k === 'str' ? '.as_deref()' : '.as_ref()'}`;
    return `&${this.atom(inside)}`;
  }

  /** `inside` as an owned value of the type `to`. */
  coerced(inside, to, node) {
    const from = inside.t;
    if (to.k === 'opt') {
      if (inside.nothing) return 'None';
      if (from.k === 'opt') return this.own(inside);
      return `Some(${this.coerced(inside, to.of, node)})`;
    }
    if (from.k === 'opt') throw new Review(node, 'a value that may not be there');
    if (to.k === 'pattern' && ['str', 'regex'].includes(from.k)) return `TextPattern::from(${this.own(inside)})`;
    if (to.k === 'struct' && from.k === 'struct' && t.key(to) !== t.key(from)) return this.rebuilt(inside, to, node);
    if (to.k !== from.k) throw new Review(node, `${from.text ?? from.k} where ${to.text ?? to.k} goes`);
    if (inside.elements) return `${inside.code}${inside.elements === 'str' ? '.map(str::to_owned)' : ''}.to_vec()`;
    return this.own(inside);
  }

  rebuilt(inside, to, node) {
    const fields = to.fields.map((field) => {
      const from = inside.t.fields.find((one) => one.name === field.name);
      if (!from) return `${snake(field.name)}: None`;
      return `${snake(field.name)}: ${this.coerced(value(`${inside.code}.${snake(field.name)}`, from.t, 'place'), field.t, node)}`;
    });
    return `${this.spell('owned', to, node).replace(/<.*/, '')} { ${fields.join(', ')} }`;
  }

  returned(inside, to, node) {
    if (to.k === 'num' && inside.int) return `${inside.code} as f64`;
    if (to.k === 'fn') return inside.code;
    const moved = inside.variable && !this.ctx.frames.length && inside.own === 'place';
    if (moved && to.k === inside.t.k && t.key(to) === t.key(inside.t) && !this.ctx.closure) return inside.code;
    return this.coerced(inside, to, node);
  }

  /** `inside` as an argument for a parameter of the type `to`. */
  argument(inside, to, node) {
    const from = inside.t;
    if (to.k === 'pattern') return this.text(inside, node);
    if (to.k === 'opt') {
      if (inside.nothing) return 'None';
      if (from.k === 'opt') return this.borrowed(inside);
      return `Some(${this.argument(inside, to.of, node)})`;
    }
    if (from.k === 'opt') throw new Review(node, 'a value that may not be there');
    if (to.k === 'struct' && t.key(to) !== t.key(from)) return `&${this.rebuilt(inside, to, node)}`;
    if (to.k !== from.k) throw new Review(node, `${from.text ?? from.k} where ${to.text ?? to.k} goes`);
    if (to.k === 'vec' && inside.elements) return `&${inside.elements === 'str' ? this.coerced(inside, to, node) : inside.code}`;
    return this.borrowed(inside);
  }

  /** What a locator looks for: a text or a regular expression. */
  text(inside, node) {
    if (!['str', 'regex', 'pattern'].includes(inside.t.k)) throw new Review(node, `looking for ${inside.t.text ?? inside.t.k}`);
    if (inside.t.k === 'str') return inside.own === 'place' ? `&${this.atom(inside)}` : inside.code;
    return this.own(inside);
  }

  /** The value of a condition, or `fixed` when it's known here. */
  condition(node) {
    const {ts} = this;
    const bare = this.bare(node);
    const K = ts.SyntaxKind;
    if (bare.kind === K.TrueKeyword) return {fixed: true};
    if (bare.kind === K.FalseKeyword) return {fixed: false};
    if (ts.isPrefixUnaryExpression(bare) && bare.operator === K.ExclamationToken) {
      const inside = this.condition(bare.operand);
      return inside.fixed === undefined ? {code: `!${inside.loose ? `(${inside.code})` : inside.code}`, negated: inside} : {...inside, fixed: !inside.fixed};
    }
    if (ts.isBinaryExpression(bare)) {
      const kind = bare.operatorToken.kind;
      if (kind === K.AmpersandAmpersandToken || kind === K.BarBarToken) {
        const stops = kind === K.BarBarToken;
        const left = this.condition(bare.left);
        if (left.fixed === stops) return left;
        const right = this.condition(bare.right);
        if (left.fixed !== undefined) return right;
        if (right.fixed !== undefined) return right.fixed === stops ? right : left;
        const wrap = (side) => (side.loose && side.joined !== kind ? `(${side.code})` : side.code);
        return {code: `${wrap(left)} ${stops ? '||' : '&&'} ${wrap(right)}`, loose: true, joined: kind};
      }
      const known = this.environment(bare);
      if (known) return known;
    }
    if (ts.isCallExpression(bare) && bare.expression.getText() === 'usesMetro') return {fixed: false, why: 'the app under test is a build, without Metro'};
    const inside = this.settled(this.expression(bare));
    switch (inside.t.k) {
      case 'bool': return {code: inside.code, loose: inside.loose};
      case 'str': return {code: `!${this.atom(inside)}.is_empty()`};
      case 'num': return {code: `${this.float(inside)} != 0.0`, loose: true};
      case 'opt':
        if (inside.t.of.k === 'str') return {code: `${this.borrowed(inside)}.is_some_and(|text| !text.is_empty())`};
        if (inside.t.of.k === 'bool') return {code: `${this.atom(inside)} == Some(true)`, loose: true};
        if (inside.t.of.k === 'num') return {code: `${this.atom(inside)}.is_some_and(|number| number != 0.0)`};
        return {code: `${this.atom(inside)}.is_some()`};
      // It fails when there's none, so it's always there.
      case 'loc': case 'frame': case 'struct': case 'vec': case 'day': return {fixed: true, why: 'the value is always there'};
      default: throw new Review(node, `a condition on ${inside.t.text ?? inside.t.k}`);
    }
  }

  /** Comparisons with the platform and with the variables of the suite's environment. */
  environment(node) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    const equal = [K.EqualsEqualsEqualsToken, K.EqualsEqualsToken].includes(node.operatorToken.kind);
    if (!equal && ![K.ExclamationEqualsEqualsToken, K.ExclamationEqualsToken].includes(node.operatorToken.kind)) return undefined;
    const left = this.bare(node.left);
    const right = this.bare(node.right);
    if (!ts.isStringLiteral(right)) return undefined;
    if (right.text === 'LOCATOR_NOT_FOUND' && ts.isPropertyAccessExpression(left) && left.name.text === 'code') {
      const failed = this.expression(left.expression);
      if (failed.t.k === 'failure') return {code: `${equal ? '' : '!'}${failed.code}.is_not_found()`};
    }
    const name = ts.isPropertyAccessExpression(left) ? left.name.text : ts.isIdentifier(left) ? left.text : '';
    if (name === 'platform') {
      if (!PLATFORMS.includes(right.text)) return {fixed: !equal, why: `runs only on ${right.text}`};
      const only = PLATFORMS.filter((one) => (one === right.text) === equal);
      return {code: `crate::platform() ${equal ? '==' : '!='} ${platformOf(right.text)}`, loose: true, only};
    }
    if (left.getText().startsWith('process.env.')) return {fixed: !equal, why: `runs only with ${name} set`};
    return undefined;
  }

  expression(node, expected) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    if (ts.isParenthesizedExpression(node)) {
      const inside = this.expression(node.expression, expected);
      return inside.loose ? {...inside, code: `(${inside.code})`, loose: false} : inside;
    }
    if (ts.isAsExpression(node) || ts.isNonNullExpression(node) || ts.isSatisfiesExpression(node)) return this.expression(node.expression, expected);
    if (ts.isAwaitExpression(node)) return this.settled(this.expression(node.expression, expected));
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return value(string(node.text), t.str, 'ref', {constant: true, literal: node.text});
    if (ts.isNumericLiteral(node)) return value(number(Number(node.text)), t.num, 'copy', {constant: true, literal: Number(node.text)});
    if (node.kind === K.TrueKeyword || node.kind === K.FalseKeyword) return value(node.getText(), t.bool, 'copy');
    if (node.kind === K.NullKeyword || node.getText() === 'undefined') return value('None', expected?.k === 'opt' ? expected : t.opt(t.str), 'own', {nothing: true});
    if (ts.isRegularExpressionLiteral(node)) return this.regularExpression(node);
    if (ts.isTemplateExpression(node)) return this.template(node);
    if (ts.isIdentifier(node)) return this.identifier(node);
    if (ts.isPropertyAccessExpression(node)) return this.property(node);
    if (ts.isElementAccessExpression(node)) return this.element(node);
    if (ts.isCallExpression(node)) return this.call(node, expected);
    if (ts.isNewExpression(node)) return this.construct(node);
    if (ts.isArrowFunction(node) || ts.isFunctionExpression(node)) return this.closure(node);
    if (ts.isArrayLiteralExpression(node)) return this.array(node, expected);
    if (ts.isObjectLiteralExpression(node)) return this.object(node, expected);
    if (ts.isConditionalExpression(node)) return this.choice(node, expected);
    if (ts.isPrefixUnaryExpression(node)) {
      if (node.operator === K.ExclamationToken) return this.truth(this.condition(node));
      const inside = this.expression(node.operand);
      if (node.operator === K.MinusToken) return value(`-${this.atom({...inside, code: this.float(inside)})}`, t.num, 'copy', {constant: inside.constant, literal: inside.literal === undefined ? undefined : -inside.literal});
      if (node.operator === K.PlusToken && inside.t.k === 'num') return inside;
    }
    if (ts.isBinaryExpression(node)) return this.binary(node);
    throw new Review(node, `${ts.SyntaxKind[node.kind]}: ${node.getText().slice(0, 60)}`);
  }

  truth(condition) {
    return value(condition.fixed === undefined ? condition.code : String(condition.fixed), t.bool, 'copy', {loose: condition.loose});
  }

  regularExpression(node) {
    const [, source, flags] = /^\/(.*)\/([a-z]*)$/s.exec(node.text);
    try {
      return value(`${this.use('regex')}(${raw(rustRegex(source, flags))})`, t.regex, 'own', {source});
    } catch (reason) {
      if (typeof reason !== 'string') throw reason;
      throw new Review(node, reason);
    }
  }

  template(node) {
    const pieces = [node.head.text];
    const values = [];
    for (const span of node.templateSpans) {
      const inside = this.settled(this.expression(span.expression));
      if (!['str', 'num', 'failure', 'bool'].includes(inside.t.k)) throw new Review(span, `${inside.t.text ?? inside.t.k} inside a text`);
      if (inside.literal !== undefined) pieces[pieces.length - 1] += inside.literal + span.literal.text;
      else {
        values.push(inside.code);
        pieces.push(span.literal.text);
      }
    }
    if (!values.length) return value(string(pieces[0]), t.str, 'ref', {constant: true, literal: pieces[0]});
    const braces = pieces.map((piece) => string(piece).slice(1, -1).replace(/\\u\{([^}]*)\}|[{}]/g, (all, code) => (code ? String.fromCodePoint(parseInt(code, 16)) : all + all)));
    const format = `"${braces.join('{}')}", ${values.join(', ')}`;
    return value(`format!(${format})`, t.str, 'own', {format});
  }

  identifier(node) {
    const symbol = this.symbol(node);
    const binding = this.ctx.bindings.get(symbol);
    if (binding) {
      if (binding.closed) throw new Review(node, CLOSED, {quiet: true});
      const inside = value(binding.name, binding.t, binding.own, {int: binding.int, elements: binding.elements, variable: true, closure: binding.closure});
      return this.narrowed(inside, node);
    }
    if (!symbol) throw new Review(node, `the name ${node.text}`);
    const type = this.typeAt(node);
    if (type.k === 'mobile') return value(this.mobile(), t.mobile, 'ref');
    if (node.text === 'platform' && type.k === 'str') return value('crate::platform().name()', t.str, 'ref');
    if (this.types.external(symbol)) throw new Review(node, node.text, {call: node.text});
    const declaration = this.ts.declaration(symbol);
    if (!declaration) throw new Review(node, `the name ${node.text}`);
    const item = this.reference(symbol, node);
    if (item.function) return value(this.path(item), this.types.function(this.checker.getSignatureFromDeclaration(item.function), item.source), 'own', {item});
    if (item.state) return value(item.state.cell === 'Cell' ? `${this.path(item)}.get()` : `${this.path(item)}.with_borrow(Clone::clone)`, item.state.t, 'own');
    if (item.map) return value(this.path(item), {k: 'map', of: item.map}, 'place', {item});
    if (item.table) return value(this.path(item), {k: 'table'}, 'place', {item});
    if (!item.value) throw new Review(node, item.errors[0]?.reason ?? CLOSED, {quiet: true});
    return value(item.value.call ? `${this.path(item)}()` : this.path(item), item.value.t, item.value.call ? 'own' : item.value.own ?? 'copy', {elements: item.value.elements, named: item.name});
  }

  /** A value that may not be there, where the checks around it say it is. */
  narrowed(inside, node) {
    if (inside.t.k !== 'opt' || !this.types.isThere(this.checker.getTypeAtLocation(node))) return inside;
    const of = inside.t.of;
    if (t.copies(of) || inside.own === 'ref') return value(`${inside.code}.unwrap()`, of, inside.own === 'ref' ? 'ref' : 'copy');
    return value(`${this.borrowed(inside)}.unwrap()`, of, 'ref');
  }

  mobile() {
    this.ctx.mobile = true;
    return 'mobile';
  }

  property(node) {
    const name = node.name.text;
    if (node.expression.getText() === 'process.env' ) throw new Review(node, `process.env.${name}`, {call: 'process.env'});
    const type = this.typeAt(node);
    if (type.k === 'mobile') return value(this.mobile(), t.mobile, 'ref');
    const from = this.settled(this.expression(node.expression));
    const optional = !!node.questionDotToken;
    if (name === 'length') {
      if (from.t.k === 'str') return value(`${this.atom(from)}.chars().count()`, t.num, 'copy', {int: true});
      if (from.t.k === 'vec') return value(`${this.atom(from)}.len()`, t.num, 'copy', {int: true});
    }
    if (from.t.k === 'frame') return value(`${this.atom(from)}.${name}`, t.num, 'copy');
    if (from.t.k === 'account') return value(`${this.atom(from)}.${name}`, t.str, 'place');
    if (from.t.k === 'regex' && name === 'source') return value(`${this.atom(from)}.as_str()`, t.str, 'ref', {source: true});
    if (from.t.k === 'failure' && name === 'message') return value(`${from.code}.message()`, t.str, 'ref');
    if (from.t.k === 'table') {
      const entry = from.item.table.get(name);
      if (entry) return value(`${from.code}(${string(name)})`, entry.t, entry.own);
    }
    if (from.t.k === 'json') return value(`${this.atom(from)}[${string(name)}]`, t.json, 'place');
    if (from.t.k === 'opt' && from.t.of.k === 'struct' && optional) {
      const field = from.t.of.fields.find((one) => one.name === name);
      if (field) {
        const inner = value(`value.${snake(name)}`, field.t, t.copies(field.t) ? 'copy' : 'place');
        return value(`${this.borrowed(from)}.${field.t.k === 'opt' ? 'and_then' : 'map'}(|value| ${this.own(inner)})`, t.opt(field.t));
      }
    }
    if (from.t.k === 'struct' && !optional) {
      const field = from.t.fields.find((one) => one.name === name);
      if (field) return this.narrowed(value(`${this.atom(from)}.${snake(name)}`, field.t, t.copies(field.t) ? 'copy' : 'place'), node);
    }
    throw new Review(node, `.${name} of ${from.t.text ?? from.t.k}`);
  }

  element(node) {
    const {ts} = this;
    const key = node.argumentExpression;
    const bare = this.bare(node.expression);
    // The groups of `regex.exec(text)`.
    if (ts.isCallExpression(bare) && ts.isPropertyAccessExpression(bare.expression) && bare.expression.name.text === 'exec' && ts.isNumericLiteral(key)) {
      const expression = this.expression(bare.expression.expression);
      const text = this.expression(bare.arguments[0]);
      return value(`${this.use('capture')}(${this.borrowed(expression)}, ${this.borrowed(text)}, ${key.text})`, t.opt(t.str), 'own');
    }
    const from = this.settled(this.expression(node.expression));
    const at = this.expression(key);
    if (from.t.k === 'table') return value(`${from.code}(${this.borrowed(at)})`, from.item.value.t, from.item.value.own);
    if (from.t.k !== 'vec' || at.t.k !== 'num') throw new Review(node, `[] of ${from.t.text ?? from.t.k}`);
    const index = at.literal !== undefined ? String(at.literal) : at.int ? `${at.code} as usize` : `${this.atom(at)} as usize`;
    const maybe = node.parent && ((ts.isBinaryExpression(node.parent) && node.parent.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken) || node.questionDotToken);
    if (maybe) return value(`${this.atom(from)}.${index === '0' ? 'first()' : `get(${index})`}.cloned()`, t.opt(from.t.of), 'own');
    return value(`${this.atom(from)}[${index}]`, from.t.of, from.elements === 'str' ? 'ref' : t.copies(from.t.of) ? 'copy' : 'place');
  }

  array(node, expected) {
    const own = expected?.k === 'vec' || expected?.k === 'tuple' ? expected : this.typeAt(node, this.title());
    const of = own.k === 'vec' && (expected || own.of.k === 'struct') ? own.of : undefined;
    const entries = node.elements.map((element) => this.settled(this.expression(element, of)));
    if (!entries.length) return value('Vec::new()', expected?.k === 'vec' ? expected : this.typeAt(node), 'own', {empty: true});
    if (expected?.k === 'tuple') return value(`(${entries.map((entry, index) => this.coerced(entry, expected.of[index], node.elements[index])).join(', ')})`, expected);
    const [first] = entries;
    if (entries.some((entry) => t.key(entry.t) !== t.key(first.t))) throw new Review(node, 'a list of different things');
    const texts = first.t.k === 'str' && entries.every((entry) => entry.own === 'ref');
    const code = `[${entries.map((entry) => (texts ? entry.code : this.own(entry))).join(', ')}]`;
    const constant = entries.every((entry) => entry.constant);
    return value(code, t.vec(first.t), 'own', {elements: texts ? 'str' : 'own', length: entries.length, constant});
  }

  object(node, expected) {
    const type = expected?.k === 'struct' ? expected : expected?.k === 'opt' && expected.of.k === 'struct' ? expected.of : this.typeAt(node, this.title());
    if (type.k === 'mobile') return value(this.mobile(), t.mobile, 'ref');
    if (type.k !== 'struct') throw new Review(node, `an object of type ${type.text ?? type.k}`);
    const given = this.options(node);
    const fields = type.fields.map((field) => {
      const one = given.get(field.name);
      return `${snake(field.name)}: ${one ? this.coerced(one.inside(field.t), field.t, one.node) : 'None'}`;
    });
    return value(`${this.spell('owned', type, node).replace(/<.*/, '')} { ${fields.join(', ')} }`, type);
  }

  /** The fields of an object, spelled out here or held in a variable. */
  options(node) {
    const {ts} = this;
    const fields = new Map();
    if (!node || node.getText() === 'undefined') return fields;
    const bare = this.bare(node);
    if (!ts.isObjectLiteralExpression(bare)) {
      const from = this.expression(bare);
      if (from.t.k === 'mobile') return fields;
      if (from.t.k !== 'struct') throw new Review(node, `options of type ${from.t.text ?? from.t.k}`);
      for (const field of from.t.fields)
        fields.set(field.name, {node, inside: () => value(`${from.code}.${snake(field.name)}`, field.t, t.copies(field.t) ? 'copy' : 'place')});
      return fields;
    }
    for (const property of bare.properties) {
      if (ts.isSpreadAssignment(property)) for (const [name, field] of this.options(property.expression)) fields.set(name, field);
      else if (ts.isShorthandPropertyAssignment(property)) fields.set(property.name.text, {node: property.name, inside: () => this.identifier(property.name)});
      else if (ts.isPropertyAssignment(property)) fields.set(property.name.text, {node: property.initializer, inside: (of) => this.settled(this.expression(property.initializer, of))});
      else throw new Review(property, 'a method inside an object');
    }
    return fields;
  }

  choice(node, expected) {
    const condition = this.condition(node.condition);
    if (condition.fixed !== undefined) {
      this.drop(condition.fixed ? node.whenFalse : node.whenTrue, condition.why ?? 'never runs');
      return this.expression(condition.fixed ? node.whenTrue : node.whenFalse, expected);
    }
    const sides = [node.whenTrue, node.whenFalse].map((side) => this.settled(this.expression(side, expected)));
    const nothing = sides.findIndex((side) => side.nothing);
    if (nothing >= 0) {
      const other = sides[1 - nothing];
      const to = t.opt(other.t);
      const [a, b] = sides.map((side) => this.coerced(side, to, node));
      return value(`if ${condition.code} { ${a} } else { ${b} }`, to, 'own', {loose: true});
    }
    if (t.key(sides[0].t) !== t.key(sides[1].t)) throw new Review(node, 'one thing or another of a different kind');
    const same = sides.every((side) => side.own === 'ref');
    const [a, b] = sides.map((side) => (same ? side.code : this.own(side)));
    return value(`if ${condition.code} { ${a} } else { ${b} }`, sides[0].t, same ? 'ref' : 'own', {loose: true});
  }

  binary(node) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    const kind = node.operatorToken.kind;
    if (kind === K.QuestionQuestionToken) {
      const left = this.settled(this.expression(node.left));
      if (left.t.k === 'json') {
        const {literal, code} = this.expression(node.right);
        if (typeof literal !== 'string') throw new Review(node, 'a value of unknown type or another that is not a text');
        return {...left, fallback: code};
      }
      // It fails when there's none, so there's always one.
      if (left.t.k !== 'opt') return left;
      const right = this.settled(this.expression(node.right, left.t.of));
      if (right.t.k === 'opt') return value(`${this.own(left)}.or_else(|| ${this.own(right)})`, left.t);
      if (right.code.includes('.await')) throw new Review(node, 'waiting for the value to use instead of a missing one');
      if (right.literal === '') return value(`${this.own(left)}.unwrap_or_default()`, left.t.of);
      if (right.constant && right.t.k === 'num') return value(`${this.own(left)}.unwrap_or(${this.float(right)})`, left.t.of);
      return value(`${this.own(left)}.unwrap_or_else(|| ${this.coerced(right, left.t.of, node.right)})`, left.t.of);
    }
    if (kind === K.BarBarToken || kind === K.AmpersandAmpersandToken) {
      const type = this.typeAt(node.left);
      if (kind === K.BarBarToken && type.k === 'str') {
        const left = this.settled(this.expression(node.left));
        const right = this.settled(this.expression(node.right));
        if (right.t.k !== 'str') throw new Review(node, 'one thing or another of a different kind');
        return value(`match ${this.own(left)} { text if text.is_empty() => ${this.own(right)}, text => text }`, t.str, 'own', {loose: true});
      }
      if (this.typeAt(node).k !== 'bool') throw new Review(node, `${node.operatorToken.getText()} between things that are not true or false`);
      return this.truth(this.condition(node));
    }
    const known = this.environment(node);
    if (known) return this.truth(known);
    const symbols = {
      [K.EqualsEqualsEqualsToken]: '==', [K.ExclamationEqualsEqualsToken]: '!=', [K.EqualsEqualsToken]: '==', [K.ExclamationEqualsToken]: '!=',
      [K.LessThanToken]: '<', [K.GreaterThanToken]: '>', [K.LessThanEqualsToken]: '<=', [K.GreaterThanEqualsToken]: '>=',
      [K.PlusToken]: '+', [K.MinusToken]: '-', [K.AsteriskToken]: '*', [K.SlashToken]: '/', [K.PercentToken]: '%'
    };
    const operator = symbols[kind];
    if (!operator) throw new Review(node, `the operator ${node.operatorToken.getText()}`);
    const left = this.settled(this.expression(node.left));
    const right = this.settled(this.expression(node.right, left.t));
    const compares = /[=<>]/.test(operator);
    if (left.t.k === 'num' && right.t.k === 'num') {
      const whole = (side) => (side.int ? side.code : Number.isInteger(side.literal) && side.literal >= 0 ? String(side.literal) : undefined);
      const ints = compares && (left.int || right.int) && whole(left) !== undefined && whole(right) !== undefined;
      const code = ints ? `${whole(left)} ${operator} ${whole(right)}` : `${this.loosened(left)} ${operator} ${this.loosened(right)}`;
      return value(code, compares ? t.bool : t.num, 'copy', {loose: true, constant: !compares && left.constant && right.constant});
    }
    if (operator === '+' && (left.t.k === 'str' || right.t.k === 'str')) return value(`format!("{}{}", ${left.code}, ${right.code})`, t.str);
    if (operator === '==' || operator === '!=') {
      if (right.nothing || left.nothing) {
        const other = right.nothing ? left : right;
        if (other.t.k !== 'opt') throw new Review(node, 'asking whether something that is always there is there');
        return value(`${this.atom(other)}.${operator === '==' ? 'is_none' : 'is_some'}()`, t.bool, 'copy');
      }
      if (left.t.k === 'opt' || right.t.k === 'opt') {
        const side = (one) => (one.t.k === 'opt' ? this.borrowed(one) : `Some(${this.borrowed(one)})`);
        return value(`${side(left)} ${operator} ${side(right)}`, t.bool, 'copy', {loose: true});
      }
      if (left.t.k === 'json' && ['str', 'num'].includes(right.t.k)) return value(`${this.atom(left)} ${operator} ${this.atom({...right, code: right.t.k === 'num' ? this.float(right) : right.code})}`, t.bool, 'copy', {loose: true});
      if (left.t.k === right.t.k && ['str', 'bool', 'day'].includes(left.t.k)) {
        if (left.t.k === 'day') throw new Review(node, 'comparing dates');
        if (right.literal === '') return value(`${operator === '!=' ? '!' : ''}${this.atom(left)}.is_empty()`, t.bool, 'copy');
        // One side is a reference and the other isn't.
        const mixed = left.t.k === 'str' && (left.own === 'ref') !== (right.own === 'ref') && left.literal === undefined && right.literal === undefined;
        const side = (one) => `${mixed && one.own === 'ref' ? '*' : ''}${this.atom(one)}`;
        return value(`${side(left)} ${operator} ${side(right)}`, t.bool, 'copy', {loose: true});
      }
    }
    throw new Review(node, `${operator} between ${left.t.text ?? left.t.k} and ${right.t.text ?? right.t.k}`);
  }

  /** A number inside an operation: JavaScript and Rust give these operators the same order. */
  loosened(side) {
    const code = this.float(side);
    return side.loose && /^(if|match) /.test(code) ? `(${code})` : code;
  }

  construct(node) {
    const name = node.expression.getText();
    const args = node.arguments ?? [];
    if (name === 'RegExp') {
      const given = this.bare(args[0]);
      const flags = args[1] && this.bare(args[1]);
      const kept = flags && !this.ts.isPropertyAccessExpression(flags) ? this.expression(flags).literal : '';
      if (kept === undefined) throw new Review(node, 'flags of a regular expression that are not written there');
      const inside = this.expression(given);
      if (inside.t.k !== 'str') throw new Review(node, 'a regular expression made from something else');
      try {
        if (inside.literal !== undefined) return value(`${this.use('regex')}(${raw(rustRegex(inside.literal, kept))})`, t.regex);
        const sources = this.ts.isTemplateExpression(given) ? [given.head, ...given.templateSpans.map((span) => span.literal)].map((part) => part.text) : [];
        sources.forEach((source) => rustRegex(source));
        if (inside.format) {
          const code = this.patternTemplate(given, kept);
          return value(`${this.use('regex')}(&format!(${code}))`, t.regex);
        }
        return value(`${this.use('regex')}(${kept ? `&format!("(?${kept.replace(/[gu]/g, '')}){}", ${inside.code})` : this.borrowed(inside)})`, t.regex);
      } catch (reason) {
        if (typeof reason !== 'string') throw reason;
        throw new Review(node, reason);
      }
    }
    if (name === 'Promise') {
      const [, wait] = /setTimeout\(\s*\w+\s*,\s*([^)]+?)\s*\)/.exec(node.getText()) ?? [];
      const callback = args[0] && this.bare(args[0]);
      const timer = callback && this.ts.isArrowFunction(callback) && this.bare(callback.body);
      if (wait && timer && this.ts.isCallExpression(timer)) return value(`${this.use('pause')}(${this.milliseconds(timer.arguments[1])})`, t.none, 'own', {async: true});
      throw new Review(node, 'new Promise', {call: 'new Promise'});
    }
    if (name === 'Date') {
      this.use('Day');
      if (!args.length) return value('Day::today()', t.day, 'copy');
      if (args.length === 3) return value(`Day::new(${args.map((argument) => this.float(this.expression(argument))).join(', ')})`, t.day, 'copy');
    }
    throw new Review(node, `new ${name}`, {call: `new ${name}`});
  }

  /** The pieces of a pattern built from a template, each as Rust writes it. */
  patternTemplate(node, flags) {
    const pieces = [rustRegex(node.head.text, flags)];
    const values = [];
    for (const span of node.templateSpans) {
      const inside = this.settled(this.expression(span.expression));
      if (!['str', 'num'].includes(inside.t.k)) throw new Review(span, `${inside.t.text ?? inside.t.k} inside a pattern`);
      if (typeof inside.literal === 'string') pieces[pieces.length - 1] += rustRegex(inside.literal) + rustRegex(span.literal.text);
      else {
        values.push(inside.code);
        pieces.push(rustRegex(span.literal.text));
      }
    }
    const text = pieces.map((piece) => piece.replace(/[{}]/g, (brace) => brace + brace)).join('{}');
    return [raw(text), ...values].join(', ');
  }

  milliseconds(node) {
    const inside = this.expression(node);
    if (inside.literal !== undefined) return this.time(duration(inside.literal));
    return `${this.use('ms')}(${this.float(inside)})`;
  }

  time(code) {
    this.use('Duration');
    return code;
  }

  closure(node) {
    const {ctx, ts} = this;
    const signature = this.checker.getSignatureFromDeclaration(node);
    const type = this.types.function(signature, this.title());
    const params = node.parameters.map((parameter, index) => {
      const of = type.params[index];
      if (!ts.isIdentifier(parameter.name)) {
        if (of.k === 'mobile') return undefined;
        throw new Review(parameter, 'a function inside another that takes its parameter apart');
      }
      if (of.k === 'mobile' || parameter.name.text === 'platform') return undefined;
      const name = local(parameter.name.text);
      ctx.bindings.set(this.symbol(parameter.name), {name, t: of, own: t.copies(of) ? 'copy' : 'ref'});
      if (of.k === 'pattern' || of.k === 'fn') throw new Review(parameter, 'a function inside another that takes a text or a pattern');
      return `${name}: ${this.spell('parameter', of, parameter)}`;
    });
    const before = ctx.closure;
    ctx.closure = true;
    const body = this.body(node, type.ret);
    ctx.closure = before;
    let mutates = false;
    for (const symbol of ctx.bindings.keys()) {
      const declared = symbol && ts.declaration(symbol);
      if (declared && (declared.pos < node.pos || declared.end > node.end) && this.isAssigned(symbol, node)) mutates = true;
    }
    const escapes = ts.isReturnStatement(node.parent) || (ts.isArrowFunction(node.parent) && node.parent.body === node);
    return value(`${type.async ? 'async ' : ''}${escapes ? 'move ' : ''}|${params.filter(Boolean).join(', ')}| {\n${body}\n}`, type, 'own', {mutates, literalClosure: true});
  }

  // Calls.

  call(node, expected) {
    const {ts} = this;
    const callee = this.bare(node.expression);
    const text = callee.getText();
    if (ts.isIdentifier(callee)) return this.callNamed(node, callee);
    if (!ts.isPropertyAccessExpression(callee)) throw new Review(node, text);
    const name = callee.name.text;
    const assertion = this.assertion(node, callee);
    if (assertion) return assertion;
    if (name === 'catch') return this.caught(node, callee);
    if (name === 'finally' && node.arguments[0] && this.onlyCleans(node.arguments[0]) === 'session') {
      this.drop(node.arguments[0], CLEAN);
      return this.expression(callee.expression);
    }
    if (name === 'toISOString' && callee.expression.getText() === 'new Date()') return value(`${this.use('now_iso')}()`, t.str);
    if (text === 'credentials.user') {
      this.use('credentials');
      return value(`credentials(${this.borrowed(this.expression(node.arguments[0]))})`, t.account);
    }
    if (text === 'Date.now') return value(`${this.use('now')}()`, t.num, 'copy');
    if (text === 'test.skip') return this.skip(node);
    if (text === 'JSON.stringify') {
      const inside = this.settled(this.expression(node.arguments[0]));
      if (inside.t.k !== 'frame') throw new Review(node, 'JSON.stringify', {call: 'JSON.stringify'});
      return value(`format!("{:?}", ${inside.code})`, t.str);
    }
    if (text.startsWith('Math.')) return this.math(node, name);
    if (text === 'Number.parseInt') return value(`${this.use('parse_int')}(${this.borrowed(this.settled(this.expression(node.arguments[0])))})`, t.num, 'copy');
    const type = this.checker.getTypeAtLocation(callee.expression);
    const symbol = type.getNonNullableType().getSymbol();
    const receiver = this.typeAt(callee.expression);
    if (receiver.k === 'mobile') return this.fixture(node, callee, symbol?.name ?? '', name);
    if (receiver.k === 'data') return this.dataMethod(node, callee, receiver);
    // What a helper returns with methods, such as a client of the API.
    const method = this.checker.getSymbolAtLocation(callee.name);
    if (receiver.k === 'unknown' && method && !this.types.external(method)) {
      let from = ts.declaration(method);
      while (from && !ts.isFunctionDeclaration(from)) from = from.parent;
      const call = from ? `${from.name.text}().${name}` : `${callee.expression.getText()}.${name}`;
      throw new Review(node, call, {call, quiet: name === 'close'});
    }
    const on = this.settled(this.expression(callee.expression));
    if (on.t.k === 'loc') return this.onLocator(node, on, name);
    return this.onValue(node, on, name, expected, !!callee.questionDotToken);
  }

  /** A call that makes or reads data. The project gives it, with its factories and its models. */
  dataMethod(node, callee, on) {
    const {ts} = this;
    const name = on ? callee.name.text : callee.text;
    if (name === 'close') {
      this.drop(node, 'there is no session of the API to close');
      return value('', t.none);
    }
    const method = this.method(node, callee, on);
    const args = method.params.map((parameter, index) => {
      const given = node.arguments[index];
      if (given) return this.argument(this.settled(this.expression(given, parameter.t)), parameter.t, given);
      if (parameter.t.k !== 'opt') throw new Review(node, `${name} without all it takes`);
      return 'None';
    });
    this.ctx.item.data.add(method);
    const from = on ? `${this.atom(this.expression(callee.expression))}.` : 'super::data::';
    return value(`${from}${method.name}(${args.join(', ')})`, method.ret, 'own', {async: true});
  }

  /** What a method that makes or reads data takes and gives. */
  method(node, callee, on) {
    const source = on ? callee.name.text : callee.text;
    const symbol = on ? this.checker.getSymbolAtLocation(callee.name) : this.symbol(callee);
    const id = `${on?.name}.${source}`;
    const known = this.methods.get(id);
    if (known) {
      // Each item notes the structs it names.
      for (const one of [...known.params.map((parameter) => parameter.t), known.ret]) if (one.k !== 'void') this.spell('owned', one, node);
      return known;
    }
    const [signature] = this.checker.getTypeAtLocation(callee).getCallSignatures();
    const title = pascal(source);
    const type = this.types.function(signature, title);
    const params = signature.getParameters().map((parameter, index) => {
      const declaration = this.ts.declaration(parameter);
      const of = type.params[index];
      return {name: local(parameter.name), t: declaration.initializer || declaration.questionToken ? t.opt(of) : of};
    });
    const call = on ? `${this.types.source(symbol)}().${source}` : source;
    const data = (of) => ['str', 'num', 'bool', 'void', 'json'].includes(of.k) || (['opt', 'vec'].includes(of.k) && data(of.of)) || (of.k === 'struct' && of.fields.every((field) => data(field.t)));
    if (![...params.map((parameter) => parameter.t), type.ret].every(data)) throw new Review(node, `${call} gives or takes more than data`, {call});
    const mark = (of, how) => {
      if (of.k === 'struct') {
        of[how] = true;
        of.fields.forEach((field) => mark(field.t, how));
      } else if (of.of) mark(of.of, how);
    };
    mark(type.ret, 'read');
    params.forEach((parameter) => mark(parameter.t, 'written'));
    const method = {
      on: on?.name, source, name: snake(source), params, ret: type.ret, at: this.at(this.ts.declaration(symbol)),
      takes: params.map((parameter) => this.spell('parameter', parameter.t, node)), gives: type.ret.k === 'void' ? '()' : this.spell('owned', type.ret, node)
    };
    this.methods.set(id, method);
    return method;
  }

  callNamed(node, callee) {
    const symbol = this.symbol(callee);
    const binding = this.ctx.bindings.get(symbol);
    if (binding) {
      if (binding.closed) throw new Review(node, CLOSED, {quiet: true});
      if (binding.t.k !== 'fn') throw new Review(node, `a call to ${callee.text}`);
      const args = binding.t.params.map((of, index) => {
        const given = node.arguments[index];
        if (of.k === 'mobile') return undefined;
        if (!given) {
          if (of.k !== 'opt') throw new Review(node, `${callee.text} without all it takes`);
          return 'None';
        }
        return this.argument(this.settled(this.expression(given, of)), of, given);
      });
      return value(`${binding.name}(${args.filter((one) => one !== undefined).join(', ')})`, binding.t.ret, 'own', {async: binding.t.async});
    }
    if (symbol && this.types.external(symbol)) {
      if (callee.text === 'String') return this.string(node);
      if (callee.text === 'Number') {
        const inside = this.settled(this.expression(node.arguments[0]));
        if (inside.t.k === 'num') return inside;
        if (inside.t.k === 'json') return value(`${this.use('json_number')}(${this.borrowed(inside)})`, t.num, 'copy');
        if (inside.t.k === 'str') return value(`${this.use('number')}(${this.borrowed(inside)})`, t.num, 'copy');
      }
      throw new Review(node, callee.text, {call: callee.text});
    }
    if (!symbol) throw new Review(node, callee.text, {call: callee.text});
    if (callee.text === 'usesMetro') return value('false', t.bool, 'copy');
    if (this.types.data.includes(callee.text)) {
      const type = this.typeAt(node);
      if (type.k === 'data') return value(`${type.name}::open()`, type);
      return this.dataMethod(node, callee, undefined);
    }
    const item = this.reference(symbol, node);
    if (!item.function) throw new Review(node, `a call to ${callee.text}`, {quiet: item.errors.length > 0});
    if (item.errors.some((error) => error.outside)) throw new Review(node, `what ${callee.text} gives`, {quiet: true});
    const signature = this.signature(item);
    const args = signature.mobile ? [this.mobile()] : [];
    signature.params.forEach((parameter, index) => {
      if (parameter.drop) return;
      const given = node.arguments[index];
      if (parameter.fields) {
        const fields = given ? this.options(given) : new Map();
        for (const field of parameter.fields) {
          const one = fields.get(field.name);
          args.push(one ? this.argument(one.inside(field.t), field.t, one.node) : 'None');
        }
      } else if (parameter.t.k === 'fn') args.push(this.functionArgument(given, parameter));
      else if (!given) args.push('None');
      else args.push(this.argument(this.settled(this.expression(given, parameter.t.k === 'opt' ? parameter.t.of : parameter.t)), parameter.t, given));
    });
    let code = `${this.path(item)}(${args.join(', ')})`;
    // A future that holds itself has no size.
    if (signature.async && this.stack.includes(item)) code = `Box::pin(${code})`;
    return value(code, signature.ret, 'own', {async: signature.async});
  }

  functionArgument(given, parameter) {
    if (given) {
      const inside = this.expression(given, parameter.t);
      if (inside.t.k !== 'fn') throw new Review(given, 'a function made somewhere else');
      if (inside.t.async !== parameter.t.async) throw new Review(given, 'a function that waits where one that does not goes');
      const unused = parameter.t.params.length - inside.t.params.length;
      if (unused && inside.literalClosure) return inside.code.replace(/\|([^|]*)\|/, (_, taken) => `|${[taken, ...Array(unused).fill('_')].filter(Boolean).join(', ')}|`);
      return inside.variable ? `${parameter.t.async ? '&' : '&mut '}${inside.code}` : inside.code;
    }
    const ignored = parameter.t.params.map(() => '_').join(', ');
    if (!parameter.initializer) {
      if (parameter.t.ret.k !== 'void') throw new Review(parameter.node, 'a function that may not be there');
      return `${parameter.t.async ? 'async ' : ''}|${ignored}| {}`;
    }
    return this.closure(this.bare(parameter.initializer)).code;
  }

  skip(node) {
    const [when] = node.arguments;
    const condition = when && this.condition(when);
    if (condition?.fixed === false) {
      this.drop(node, `test.skip: ${condition.why ?? 'never'}`);
      return value('', t.none);
    }
    // The test doesn't start on the others.
    const {item} = this.ctx;
    if (condition?.only && item.test && node.parent.parent === item.declaration.arguments.at(-1).body) {
      item.platforms = item.platforms.filter((one) => !condition.only.includes(one));
      return value('', t.none);
    }
    throw new Review(node, 'test.skip', {call: 'test.skip'});
  }

  string(node) {
    const inside = this.settled(this.expression(node.arguments[0]));
    if (inside.t.k === 'str') return inside;
    if (inside.t.k === 'json' && inside.fallback) return value(`${this.use('json_text')}(${this.borrowed(inside)}, ${inside.fallback})`, t.str);
    if (!['num', 'bool', 'failure'].includes(inside.t.k)) throw new Review(node, `String(${inside.t.text ?? inside.t.k})`);
    return value(`${this.atom(inside)}.to_string()`, t.str);
  }

  math(node, name) {
    const args = node.arguments.map((argument) => this.expression(argument));
    const [first, ...rest] = args.map((inside, index) => (index || !inside.loose ? this.float(inside) : `(${this.float(inside)})`));
    const receiver = /^-?\d+\.\d+$/.test(first) ? `${first.startsWith('-') ? `(${first})` : first}_f64` .replace(/\)_f64$/, '_f64)') : first;
    const methods = {abs: 'abs', floor: 'floor', ceil: 'ceil', min: 'min', max: 'max'};
    if (!methods[name]) throw new Review(node, `Math.${name}`, {call: `Math.${name}`});
    const code = rest.length ? rest.reduce((code, one) => `${code}.${methods[name]}(${one})`, receiver) : `${receiver}.${methods[name]}()`;
    return value(code, t.num, 'copy');
  }

  /** `step.catch(() => value)` */
  caught(node, callee) {
    const {ts} = this;
    const step = this.expression(callee.expression);
    if (!step.async) throw new Review(node, 'catch', {call: 'Promise.catch'});
    const handler = this.bare(node.arguments[0]);
    if (!ts.isArrowFunction(handler) || handler.parameters.length) throw new Review(node, 'a catch that uses the error', {call: 'Promise.catch'});
    const tried = `${this.use('attempt')}(${step.code}).await`;
    if (ts.isBlock(handler.body)) {
      const statements = handler.body.statements;
      if (!statements.length) return value(`let _ = ${tried}`, t.none);
      if (statements.length === 1 && ts.isThrowStatement(statements[0])) return value(`${tried}.unwrap_or_else(|_| ${this.throw(statements[0].expression)})`, step.t);
      throw new Review(node, 'a catch that does more', {call: 'Promise.catch'});
    }
    const instead = this.expression(handler.body, step.t);
    if (instead.nothing && step.t.k !== 'opt') return value(`${tried}.ok()`, t.opt(step.t));
    if (instead.async) throw new Review(node, 'a catch that waits', {call: 'Promise.catch'});
    return value(`${tried}.unwrap_or_else(|_| ${this.coerced(instead, step.t, handler.body)})`, step.t);
  }

  // The app, its screen and the device.

  fixture(node, callee, kind, name) {
    const args = node.arguments;
    const mobile = this.mobile();
    const wait = (code) => value(code, t.none, 'own', {async: true});
    const found = this.finder(node, mobile, name);
    if (found) return found;
    const call = `${callee.expression.getText()}.${name}`;
    const unknown = () => new Review(node, call, {call});
    const agent = (...words) => wait(`${mobile}.agent_device(&[${words.join(', ')}])`);
    const point = (argument) => {
      const fields = this.options(argument);
      return ['x', 'y'].map((axis) => this.float(fields.get(axis).inside(t.num)));
    };
    switch (name) {
      case 'open': case 'restart': return kind === 'App' ? wait(`${mobile}.restart()`) : (() => { throw unknown(); })();
      case 'back': return agent('"back"');
      case 'dismissKeyboard': return wait(`${this.use('dismiss_keyboard')}(${mobile})`);
      case 'openLink': return wait(`${this.use('open_link')}(${mobile}, ${this.borrowed(this.expression(args[0]))})`);
      case 'home': return agent('"home"');
      case 'setPermission': return agent('"settings"', '"permission"', this.borrowed(this.expression(args[1])), this.borrowed(this.expression(args[0])));
      case 'installApp':
        if (args.length) throw unknown();
        this.drop(node, 'the app is already installed: each test starts with it new');
        return value('', t.none);
      case 'tapAt': {
        const [x, y] = point(args[0]);
        return wait(`${this.use('tap_at')}(${mobile}, ${x}, ${y})`);
      }
      case 'swipe': {
        const fields = this.options(args[0]);
        if (fields.has('from')) {
          const [from, to] = ['from', 'to'].map((end) => `(${point(fields.get(end).node).join(', ')})`);
          return wait(`${this.use('swipe')}(${mobile}, ${from}, ${to})`);
        }
        return wait(`${this.use('scroll')}(${mobile}, ${this.direction(fields)})`);
      }
      case 'scrollUntilVisible': {
        const target = this.expression(args[0]);
        const fields = this.options(args[1]);
        return wait(`${mobile}.scroll_until_visible(&${this.timed(target, fields, true)}, ${this.direction(fields)})`);
      }
      default: throw unknown();
    }
  }

  direction(fields) {
    const given = fields.get('direction')?.inside(t.str);
    this.use('Direction');
    if (!given) return 'Direction::Down';
    if (given.literal) return `Direction::${pascal(given.literal)}`;
    this.use('direction');
    return `direction(${given.t.k === 'opt' ? this.borrowed(given) : `Some(${this.borrowed(given)})`})`;
  }

  /** `getBy…`, on the screen or inside a locator. */
  finder(node, on, name) {
    const names = {getByTestId: 'get_by_test_id', getByText: 'get_by_text', getByLabel: 'get_by_label', getByPlaceholder: 'get_by_placeholder', getByDisplayValue: 'get_by_value'};
    const [first, second, third] = node.arguments;
    const more = {t: t.loc};
    if (names[name]) {
      this.only(second, ['visible'], name);
      return value(`${on}.${names[name]}(${this.text(this.expression(first), first)})`, more.t);
    }
    if (name === 'getByRole') {
      const role = this.expression(first).literal;
      if (!['button', 'link', 'textbox', 'switch'].includes(role)) throw new Review(node, `getByRole('${role}')`, {call: `getByRole('${role}')`});
      let code = `${on}.get_by_role(${string(role)})`;
      const isName = second && !this.ts.isObjectLiteralExpression(this.bare(second));
      const options = isName ? third : second;
      this.only(options, ['visible', 'name'], name);
      const named = isName ? this.expression(second) : this.options(options).get('name')?.inside();
      if (named) code += `.named(${this.text(named, second)})`;
      return value(code, more.t);
    }
    if (name === 'locator') {
      const selector = this.expression(first).literal;
      if (selector === 'role=ScrollView') return value(`${on}.get_by_role("scroll-view")`, more.t);
      const id = /^id=(\S+)$/.exec(selector ?? '')?.[1];
      if (id) return value(`${on}.get_by_test_id(${string(id)})`, more.t);
      throw new Review(node, `device.locator('${selector}')`, {call: 'device.locator'});
    }
    return undefined;
  }

  only(node, known, name) {
    if (!node) return;
    for (const option of this.options(node).keys())
      if (!known.includes(option)) throw new Review(node, `${name} with ${option}`, {call: `${name}({${option}})`});
  }

  /** `locator` with the timeout of `fields`, if there's one. */
  timed(locator, fields, whole = false) {
    if (locator.t.k !== 'loc') throw new Review(fields.get('timeout')?.node, 'waiting for something else');
    const field = fields.get('timeout');
    if (!field) return whole && locator.own === 'ref' ? `*${locator.code}` : this.atom(locator);
    const time = field.inside(t.num);
    const own = this.own(locator);
    if (time.nothing) return own;
    if (time.t.k === 'opt') return `${this.use('within')}(${own}, ${time.code})`;
    return `${own}.timeout(${time.literal !== undefined ? this.time(duration(time.literal)) : `${this.use('ms')}(${this.float(time)})`})`;
  }

  onLocator(node, on, name) {
    const args = node.arguments;
    const found = this.finder(node, this.atom(on), name);
    if (found) return found;
    const wait = (code, type = t.none, more = {}) => value(code, type, 'own', {async: true, ...more});
    const act = (method, options, ...given) => {
      const fields = this.options(options);
      for (const option of fields.keys()) if (option !== 'timeout') throw new Review(node, `${name} with ${option}`, {call: `${name}({${option}})`});
      return wait(`${this.timed(on, fields)}.${method}(${given.join(', ')})`);
    };
    const written = () => this.borrowed(this.settled(this.expression(args[0])));
    switch (name) {
      case 'first': case 'last': return value(`${this.atom(on)}.${name}()`, t.loc);
      case 'nth': {
        const at = this.expression(args[0]);
        if (at.literal < 0) throw new Review(node, 'nth from the end', {call: 'Locator.nth(-1)'});
        return value(`${this.atom(on)}.nth(${at.literal ?? `${this.float(at)} as usize`})`, t.loc);
      }
      case 'filter': {
        const fields = this.options(args[0]);
        for (const option of fields.keys()) if (option !== 'hasText') throw new Review(node, `filter with ${option}`, {call: `filter({${option}})`});
        const text = fields.get('hasText');
        const inside = text.inside();
        // A string is a part of the text here, and the whole of it elsewhere.
        const method = inside.t.k === 'regex' ? 'with_text' : 'containing';
        return value(`${this.atom(on)}.${method}(${this.text(inside, text.node)})`, t.loc);
      }
      case 'tap': case 'click': {
        const position = this.options(args[0]).get('position');
        if (!position) return act('click', args[0]);
        const fields = this.options(position.node);
        const [x, y] = ['x', 'y'].map((axis) => this.float(fields.get(axis).inside(t.num)));
        return wait(`${this.use('tap_inside')}(${this.mobile()}, ${this.borrowed(on)}, ${x}, ${y})`);
      }
      case 'fill': return act('fill', args[1], written());
      case 'clear': return act('clear', args[0]);
      case 'pressSequentially': return act('type_text', args[1], this.typed(args[0]));
      case 'press':
        if (this.expression(args[0]).literal !== 'Enter') throw new Review(node, `press(${args[0].getText()})`, {call: `press(${args[0].getText()})`});
        return wait(`${this.mobile()}.press_enter()`);
      case 'swipe': return wait(`${this.use('scroll_inside')}(${this.mobile()}, ${this.borrowed(on)}, ${this.direction(this.options(args[0]))})`);
      case 'textContent': case 'inputValue': return wait(`${this.atom(on)}.text()`, t.str);
      case 'allTextContents': return wait(`${this.use('texts')}(${this.borrowed(on)})`, t.vec(t.str));
      case 'isVisible': return wait(`${this.atom(on)}.is_visible()`, t.bool);
      case 'isHidden': return value(`!${this.atom(on)}.is_visible().await`, t.bool, 'copy', {});
      case 'count': return wait(`${this.atom(on)}.count()`, t.num, {int: true});
      case 'boundingBox': return wait(`${this.atom(on)}.frame()`, t.frame);
      default: throw new Review(node, `Locator.${name}`, {call: `Locator.${name}`});
    }
  }

  /** What is typed key by key. */
  typed(node) {
    const inside = this.expression(node);
    if (inside.t.k !== 'str') throw new Review(node, 'typing something else');
    return this.borrowed(inside);
  }

  // Assertions.

  assertion(node, callee) {
    const {ts} = this;
    let from = callee.expression;
    let negated = false;
    if (ts.isPropertyAccessExpression(from) && from.name.text === 'not') {
      negated = true;
      from = from.expression;
    }
    if (!ts.isCallExpression(from)) return undefined;
    const start = from.expression.getText().replace(/\s+/g, '');
    if (start !== 'expect' && start !== 'expect.poll') return undefined;
    const name = callee.name.text;
    if (name === 'catch') return undefined;
    this.ctx.item.assertions = (this.ctx.item.assertions ?? 0) + 1;
    if (start === 'expect.poll') return this.poll(node, from, name, negated);
    const [subject, message] = from.arguments;
    const inside = this.settled(this.expression(subject));
    if (inside.t.k === 'loc') return this.onScreen(node, inside, name, negated);
    return this.onResult(node, inside, name, negated, message);
  }

  onScreen(node, on, name, negated) {
    const args = node.arguments;
    const label = `${negated ? 'not.' : ''}${name}`;
    const plain = {
      toBeVisible: 'assert_visible', toBeHidden: 'assert_hidden', toBeEnabled: 'assert_enabled', toBeDisabled: 'assert_disabled', toBeSelected: 'assert_selected',
      'not.toBeVisible': 'assert_hidden', 'not.toBeHidden': 'assert_visible', 'not.toBeEnabled': 'assert_disabled', 'not.toBeDisabled': 'assert_enabled'
    };
    const texts = {toHaveText: 'assert_text', toHaveValue: 'assert_text', toContainText: 'assert_see', 'not.toContainText': 'assert_dont_see'};
    const wait = (options, method, ...given) => {
      const fields = this.options(options);
      for (const option of fields.keys()) if (option !== 'timeout') throw new Review(node, `${label} with ${option}`, {call: `${label}({${option}})`});
      return value(`${this.timed(on, fields)}.${method}(${given.join(', ')})`, t.none, 'own', {async: true});
    };
    if (plain[label]) return wait(args[0], plain[label]);
    if (texts[label]) return wait(args[1], texts[label], this.text(this.settled(this.expression(args[0])), args[0]));
    if (label === 'toHaveCount') {
      const count = this.expression(args[0]);
      return wait(args[1], 'assert_count', count.literal !== undefined ? String(count.literal) : `${this.float(count)} as usize`);
    }
    throw new Review(node, `expect(locator).${label}`, {call: `expect(locator).${label}`});
  }

  /** The matchers of a value: a condition on `code`, which refers to it. */
  matcher(node, inside, name, args) {
    const {ts} = this;
    const fields = args[0] && ts.isObjectLiteralExpression(this.bare(args[0]));
    if (fields && inside.t.k === 'vec' && inside.t.of.k === 'struct' && ['toContain', 'toContainEqual'].includes(name))
      return {is: `${this.atom(inside)}.iter().any(|one| ${this.fields(node, 'one', inside.t.of, args[0], true)})`, show: inside.code};
    if (fields && ['toEqual', 'toMatchObject'].includes(name)) {
      const whole = name === 'toEqual';
      if (inside.t.k === 'struct') return {is: this.fields(node, inside.code, inside.t, args[0], whole), show: inside.code};
      if (inside.t.k === 'opt' && inside.t.of.k === 'struct')
        return {is: `${this.borrowed(inside)}.is_some_and(|value| ${this.fields(node, 'value', inside.t.of, args[0], whole)})`, show: inside.code};
    }
    const given = args[0] && this.settled(this.expression(args[0], inside.t));
    const type = inside.t.k;
    switch (name) {
      case 'toBe': case 'toEqual': {
        if (type === 'num') return inside.int && Number.isInteger(given.literal) ? {is: `${inside.code} == ${given.literal}`, equal: [inside.code, String(given.literal)]} : {is: `${this.float(inside)} == ${this.float(given)}`, equal: [this.float(inside), this.float(given)]};
        if (type === 'bool') return given.code === 'true' ? {is: inside.code} : given.code === 'false' ? {is: `!(${inside.code})`} : {is: `${inside.code} == ${given.code}`};
        if (type === 'str' && given.t.k === 'str') return given.literal === '' ? {is: `${this.atom(inside)}.is_empty()`} : {is: `${inside.deref ? '*' : ''}${this.atom(inside)} == ${this.atom(given)}`, equal: [inside.code, given.code]};
        if (type === 'opt' && given.nothing) return {is: `${this.atom(inside)}.is_none()`};
        if (type === 'opt' && (given.t.k === inside.t.of.k || given.t.k === 'opt') && ['str', 'num', 'bool'].includes(inside.t.of.k)) {
          const expected = given.t.k === 'opt' ? this.borrowed(given) : `Some(${this.borrowed(given)})`;
          return {is: `${this.borrowed(inside)} == ${expected}`, equal: [this.borrowed(inside), expected]};
        }
        if (type === 'json' && given.t.k === 'str') return {is: `${this.atom(inside)} == ${this.atom(given)}`, equal: [inside.code, given.code]};
        if (type === 'vec' && given.empty) return {is: `${this.atom(inside)}.is_empty()`};
        if (type === 'vec' && given.t.k === 'vec') return {is: `${this.atom(inside)}[..] == ${given.code}[..]`, equal: [inside.code, given.code]};
        break;
      }
      case 'toHaveLength': if (type === 'vec') return {is: `${this.atom(inside)}.len() == ${given.literal}`, equal: [`${this.atom(inside)}.len()`, String(given.literal)]}; break;
      case 'toMatch': if (type === 'str' && given.t.k === 'regex') return {is: `${given.code}.is_match(${this.borrowed(inside)})`}; break;
      case 'toContain':
        if (type === 'str' && given.t.k === 'str') return {is: `${this.atom(inside)}.contains(${this.borrowed(given)})`};
        if (type === 'vec' && given.t.k === 'str') return {is: `${this.atom(inside)}.iter().any(|one| one == ${this.borrowed(given)})`};
        break;
      case 'toBeTruthy': if (type === 'str') return {is: `!${this.atom(inside)}.is_empty()`}; if (type === 'bool') return {is: inside.code}; if (type === 'opt') return {is: this.optional(inside)}; break;
      case 'toBeNull': if (type === 'opt') return {is: `${this.atom(inside)}.is_none()`}; break;
      case 'toBeDefined': if (type === 'opt') return {is: `${this.atom(inside)}.is_some()`}; break;
      case 'toBeGreaterThan': if (type === 'num') return {is: `${this.float(inside)} > ${this.float(given)}`}; break;
      case 'toBeGreaterThanOrEqual': if (type === 'num') return {is: `${this.float(inside)} >= ${this.float(given)}`}; break;
      case 'toBeLessThan': if (type === 'num') return {is: `${this.float(inside)} < ${this.float(given)}`}; break;
      default:
    }
    throw new Review(node, `expect(${inside.t.text ?? type}).${name}`, {call: `expect(value).${name}`});
  }

  /** Whether the fields of `code` are the ones written in `node`, and there are no others if `whole`. */
  fields(node, code, of, written, whole) {
    const given = this.options(written);
    const missing = whole ? of.fields.find((field) => !given.has(field.name)) : undefined;
    if (missing) throw new Review(node, `an object without its ${missing.name}`);
    const all = [...given].map(([name, one]) => {
      const field = of.fields.find((known) => known.name === name);
      if (!field) throw new Review(one.node, `the field ${name}`);
      return this.matcher(node, value(`${code}.${snake(name)}`, field.t, t.copies(field.t) ? 'copy' : 'place'), 'toEqual', [one.node]).is;
    });
    return all.join(' && ');
  }

  optional(inside) {
    if (inside.t.of.k === 'str') return `${this.borrowed(inside)}.is_some_and(|text| !text.is_empty())`;
    if (inside.t.of.k === 'bool') return `${this.atom(inside)} == Some(true)`;
    if (inside.t.of.k === 'num') return `${this.atom(inside)}.is_some_and(|number| number != 0.0)`;
    return `${this.atom(inside)}.is_some()`;
  }

  onResult(node, inside, name, negated, message) {
    const structured = inside.t.k === 'struct' || (['opt', 'vec'].includes(inside.t.k) && inside.t.of.k === 'struct');
    const read = structured && /[(]/.test(inside.code);
    if (read) return value(`{\nlet value = ${inside.code};\n${this.onResult(node, value('value', inside.t, 'place'), name, negated, message).code};\n}`, t.none);
    const {is, equal, show} = this.matcher(node, inside, name, node.arguments);
    let note = '';
    if (message) {
      const text = this.expression(message);
      note = text.format ? `, ${text.format}` : `, "{}", ${text.code}`;
    }
    if (equal) return value(`${negated ? 'assert_ne' : 'assert_eq'}!(${equal.join(', ')}${note})`, t.none);
    const shown = show ? [', "{}, it is {:?}", ', `, ${show}`] : [', "{}", ', ''];
    return value(`assert!(${negated ? `!(${is})` : is}${note || `${shown[0]}${string(`expect(${node.expression.expression.getText().replace(/^expect\(|\)(\.not)?$/g, '')})${negated ? '.not' : ''}.${name}`)}${shown[1]}`})`, t.none);
  }

  poll(node, from, name, negated) {
    const [read, options] = from.arguments;
    const closure = this.closure(this.bare(read));
    const fields = this.options(options);
    for (const option of fields.keys()) if (!['timeout', 'interval', 'intervals'].includes(option)) throw new Review(node, `expect.poll with ${option}`, {call: `expect.poll({${option}})`});
    const time = fields.get('timeout')?.inside(t.num);
    const limit = !time ? this.time('Duration::from_secs(5)') : time.literal !== undefined ? this.time(duration(time.literal)) : `${this.use('ms')}(${this.float(time)})`;
    const type = closure.t.ret;
    const subject = value(t.copies(type) ? '*value' : 'value', type, t.copies(type) ? 'copy' : 'ref', {int: closure.int, deref: true});
    const {is} = this.matcher(node, subject, name, node.arguments);
    const expected = `${negated ? 'not ' : ''}${name}(${node.arguments.map((argument) => argument.getText()).join(', ')})`;
    const code = closure.t.async ? closure.code : `async ${closure.code}`;
    return value(`${this.use('poll')}(${limit}, ${string(expected)}, ${code}, |value| ${negated ? `!(${is})` : is})`, t.none, 'own', {async: true});
  }

  // Texts, lists, dates and the rest of JavaScript.

  onValue(node, on, name, expected, optional) {
    const args = node.arguments;
    const code = this.atom(on);
    const given = (index, type) => this.settled(this.expression(args[index], type));
    const text = (index) => this.borrowed(given(index));
    const integer = (index) => {
      const inside = given(index);
      return inside.literal !== undefined ? String(inside.literal) : `${this.atom({...inside, code: this.float(inside)})} as i64`;
    };
    const kind = on.t.k;
    if (kind === 'str') {
      switch (name) {
        case 'slice': return value(`${this.use('slice')}(${this.borrowed(on)}, ${integer(0)}, ${args[1] ? `Some(${integer(1)})` : 'None'})`, t.str);
        case 'charAt': return value(`${this.use('slice')}(${this.borrowed(on)}, ${integer(0)}, Some(${integer(0)} + 1))`, t.str);
        case 'trim': return value(`${code}.trim().to_owned()`, t.str);
        case 'toLowerCase': return value(`${code}.to_lowercase()`, t.str);
        case 'toUpperCase': return value(`${code}.to_uppercase()`, t.str);
        case 'toString': return on;
        case 'startsWith': return value(`${code}.starts_with(${text(0)})`, t.bool, 'copy');
        case 'endsWith': return value(`${code}.ends_with(${text(0)})`, t.bool, 'copy');
        case 'includes': return value(`${code}.contains(${text(0)})`, t.bool, 'copy');
        case 'repeat': return value(`${code}.repeat(${this.float(given(0))} as usize)`, t.str);
        case 'split': return value(`${code}.split(${text(0)}).map(str::to_owned).collect::<Vec<_>>()`, t.vec(t.str));
        case 'padStart': return value(`${this.use('pad_start')}(${this.borrowed(on)}, ${this.float(given(0))} as usize, ${args[1] ? text(1) : '" "'})`, t.str);
        case 'replace': {
          const what = given(0);
          const into = given(1);
          if (into.literal === undefined) throw new Review(node, 'a replacement that is not written there', {call: 'string.replace'});
          if (what.t.k === 'regex') {
            const all = /\/[a-z]*g[a-z]*$/.test(this.bare(args[0]).getText());
            return value(`${what.code}.${all ? 'replace_all' : 'replace'}(${this.borrowed(on)}, ${raw(replacement(into.literal))}).into_owned()`, t.str);
          }
          return value(`${code}.replacen(${this.borrowed(what)}, ${into.code}, 1)`, t.str);
        }
        default:
      }
    }
    if (kind === 'num') {
      const digits = name === 'toFixed' ? (args[0] ? given(0).literal : 0) : undefined;
      if (digits !== undefined) return value(`format!("{:.${digits}}", ${this.float(on)})`, t.str);
      if (name === 'toString' && !args.length) return value(`${this.atom({...on, code: this.float(on)})}.to_string()`, t.str);
    }
    if (kind === 'day') {
      const parts = {getDate: 'date', getMonth: 'month', getFullYear: 'full_year'};
      if (parts[name]) return value(`${code}.${parts[name]}()`, t.num, 'copy');
    }
    if (kind === 'regex' && name === 'test') return value(`${code}.is_match(${text(0)})`, t.bool, 'copy');
    if (kind === 'map') {
      const [key] = [given(0)];
      if (name === 'get') return value(`${on.code}.with_borrow(|map| map.get(${this.borrowed(key).replace(/^&(\w+)$/, '$1.as_str()')}).cloned())`, t.opt(on.t.of));
      if (name === 'set') return value(`${on.code}.with_borrow_mut(|map| map.insert(${this.own(key)}, ${this.coerced(given(1), on.t.of, args[1])}))`, t.none);
    }
    if (kind === 'vec') return this.onList(node, on, name, given);
    if (kind === 'opt' && optional) {
      // `value?.trim()`
      const inner = this.onValue(node, value('value', on.t.of, 'place'), name, expected, false);
      return value(`${this.own(on)}.map(|value| ${this.own(inner)})`, t.opt(inner.t));
    }
    throw new Review(node, `.${name}() of ${on.t.text ?? kind}`, {call: `${on.t.text ?? {str: 'string', vec: 'list', num: 'number', day: 'Date'}[kind] ?? kind}.${name}`});
  }

  onList(node, on, name, given) {
    const list = this.atom(on);
    const iterate = on.elements === 'str' ? `${list}.iter().copied()` : `${list}.iter()`;
    const callback = () => {
      const closure = this.closure(this.bare(node.arguments[0]));
      if (closure.t.async) throw new Review(node, `.${name}() with a function that waits`, {call: `list.${name}`});
      const [, taken, body] = /^\|([^|]*)\| ([\s\S]*)$/.exec(closure.code);
      return {name: taken.split(':')[0] || '_', body, ret: closure.t.ret};
    };
    switch (name) {
      case 'push': return value(`${on.code}.push(${this.coerced(given(0, on.t.of), on.t.of, node)})`, t.none);
      case 'join': return value(`${list}.join(${this.borrowed(given(0))})`, t.str);
      case 'includes': return value(`${iterate}.any(|one| one == ${this.borrowed(given(0))})`, t.bool, 'copy');
      case 'reverse': return value(`${iterate}.rev().map(ToOwned::to_owned).collect::<Vec<_>>()`, on.t);
      case 'indexOf': return value(`${iterate}.position(|one| ${on.elements === 'str' ? '' : '*'}one == ${this.atom(given(0))}).map_or(-1.0, |index| index as f64)`, t.num, 'copy');
      case 'slice': {
        const [from, to] = [0, 1].map((index) => node.arguments[index] && given(index).literal);
        if (from === undefined || from < 0 || (node.arguments[1] && to === undefined)) {
          const position = (index) => `${this.atom({...given(index), code: this.float(given(index))})} as i64`;
          return value(`${this.use('part')}(${this.borrowed(on)}, ${position(0)}, ${node.arguments[1] ? `Some(${position(1)})` : 'None'})`, on.t);
        }
        const rest = to === undefined ? '' : to < 0 ? `.take(${list}.len().saturating_sub(${from - to}))` : `.take(${Math.max(0, to - from)})`;
        return value(`${list}.iter().skip(${from})${rest}.cloned().collect::<Vec<_>>()`, on.t);
      }
      case 'every': case 'some': {
        const {name: one, body} = callback();
        return value(`${iterate}.${name === 'every' ? 'all' : 'any'}(|${t.copies(on.t.of) ? '&' : ''}${one}| ${body})`, t.bool, 'copy');
      }
      case 'filter': case 'find': {
        const {name: one, body} = callback();
        const end = name === 'find' ? '' : '.collect::<Vec<_>>()';
        const owned = on.elements === 'str' ? '.map(str::to_owned)' : '.cloned()';
        return value(`${iterate}.${name}(|&${t.copies(on.t.of) ? '&' : ''}${one}| ${body})${owned}${end}`, name === 'find' ? t.opt(on.t.of) : on.t);
      }
      case 'map': {
        const {name: one, body, ret} = callback();
        this.spell('owned', ret, node);
        return value(`${iterate}.map(|${t.copies(on.t.of) ? '&' : ''}${one}| ${body}).collect::<Vec<_>>()`, t.vec(ret));
      }
      default:
    }
    throw new Review(node, `.${name}() of a list`, {call: `list.${name}`});
  }
}
