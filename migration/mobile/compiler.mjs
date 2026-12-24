// Compiles the TypeScript of an `e2e` suite (tester.army, with `@e2e-dev/mobile`) to Rust that
// drives the app with `Mobile` of laravel-browser-rs. It only reads the suite: nothing of it runs.
//
// What it can't translate throws a `Review`, with the node it's about. A test is only generated
// when it and every helper it reaches translate whole.
import {relative} from 'node:path';
import {RESERVED_MODULES, constant, duration, local, number, pascal, raw, regex as rustRegex, replacement, snake, string, unique, unquoted} from './names.mjs';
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

/** Why what only removes data isn't in the test: the project gives each one a clean database. */
export const CLEAN = 'it only removes data, and each test starts with a clean database';
/** The first word of the methods of the API that remove, and of those that only read. */
/** The methods that change the list they are called on. */
const CHANGES = new Set(['copyWithin', 'fill', 'pop', 'push', 'reverse', 'shift', 'sort', 'splice', 'unshift']);
const SHARED = 'a change to a list of someone else';
const REMOVES = new Set(['cancel', 'clean', 'clear', 'delete', 'destroy', 'disable', 'discard', 'purge', 'remove', 'reset', 'revoke', 'undo']);
const READS = new Set(['count', 'fetch', 'find', 'get', 'has', 'is', 'list', 'read', 'search']);
const CLOSED = 'a value of a helper in review';
const value = (code, type, own = 'own', more = {}) => ({code, t: type, own, ...more});

export class Compiler {
  constructor({ts, program, checker}, root, profile = {}) {
    Object.assign(this, {ts, program, checker, root, profile});
    this.types = new t.Types(ts, this.checker, profile.data);
    this.methods = new Map();
    this.items = new Map();
    this.modules = new Map();
    this.scopes = new Map();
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
      symbol, declaration, module, source: symbol.name, ...this.at(declaration),
      errors: [], calls: [], dropped: [], structs: new Set(), uses: new Set(), data: new Set(), code: ''
    };
    this.items.set(symbol, item);
    this.name(item, local(symbol.name));
    const initializer = ts.isVariableDeclaration(declaration) && declaration.initializer && this.bare(declaration.initializer);
    // Without a body it's only declared, and its code is not here.
    if (ts.isFunctionDeclaration(declaration)) item.function = declaration.body && declaration;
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
    const file = this.file(node);
    if (!this.modules.has(file)) this.modules.set(file, unique(snake(file.replace(/\.ts$/, '')), this.scope('crate', RESERVED_MODULES), '_'));
    return this.modules.get(file);
  }

  /** The names taken in a scope of the generated code: a module, or the methods of a client. */
  scope(name, taken = ['laravel_test']) {
    if (!this.scopes.has(name)) this.scopes.set(name, new Set(taken));
    return this.scopes.get(name);
  }

  /** Calls an item `name`, in place of the one it had. */
  name(item, name) {
    const scope = this.scope(item.module);
    scope.delete(item.name);
    item.name = unique(name, scope, '_');
  }

  /** Compiles inside `item`, whose errors it keeps. */
  within(item, compile) {
    const before = {ctx: this.ctx};
    this.stack.push(item);
    this.ctx = {item, bindings: new Map(), declared: new Set(), frames: [], ret: t.none, mobile: false};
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
    if (!(error instanceof Review)) error = this.failed(this.ctx.item.declaration, error);
    const {reason, node, call, quiet, outside} = error;
    this.ctx.item.errors.push({...this.at(node), reason, ...(call && {call}), ...(quiet && {quiet}), ...(outside && {outside})});
  }

  /** What the translator didn't foresee stops what it was reading, and not the other tests. */
  failed(node, error) {
    if (process.env.DEBUG) throw error;
    return new Review(node, `the translator failed: ${error.message}`, {call: 'the translator failed'});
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
        // It has to be written too.
        of.fields.forEach((field) => {
          t.owned(field.t);
          note(field.t);
        });
        this.ctx.item.structs.add(of);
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
      if (named && parameter.name.text === 'platform') {
        if (parameter.initializer) this.isGiven(parameter.initializer);
        else if (parameter.questionToken) throw new Review(parameter, 'a platform that may not be given', {call: 'platform'});
        return {drop: true, platform: true};
      }
      const of = this.types.of(type, `${title}Options`);
      const fixtures = this.types.hasFixture(type);
      if (parameter.initializer && fixtures) this.areGiven(parameter.initializer);
      if (!named && fixtures) {
        const element = this.elementOf(parameter.name, 'platform');
        if (element?.initializer && this.isPhone(element.name)) this.isGiven(element.initializer);
      }
      if (of.k === 'mobile') return {drop: true, mobile: true};
      const optional = !!(parameter.initializer || parameter.questionToken);
      if (!named) {
        if (of.k !== 'struct') throw new Review(parameter, `a parameter taken apart, of type ${of.text ?? of.k}`);
        return {
          fields: of.fields.map((field) => ({...field, element: this.elementOf(parameter.name, field.name)})),
          mobile: fixtures, optional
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
        // Without one, Rust can't tell its type.
        if (type.k === 'opt' && type.of.k === 'pattern') throw new Review(parameter.node ?? item.function, 'a text or a pattern that may not be given');
        const mutable = type.k === 'fn' && !type.async && type.ret.k === 'void' ? 'mut ' : '';
        taken.push(`${mutable}${name}: ${this.spell('parameter', type, item.function, lifetime)}`);
        const target = parameter.fields ? field.element?.name : field.node.name;
        if (!target) continue;
        if (!this.ts.isIdentifier(target)) throw new Review(target, 'an object taken apart inside another');
        // To call one that gives nothing may change what it holds: it's `FnMut`.
        const binding = {name: local(target.text), t: type, own: 'ref', parameter: true, mutates: type.k === 'fn' && !type.async && type.ret.k === 'void'};
        const initializer = parameter.fields ? field.element.initializer : field.initializer;
        if (binding.name !== name) prologue.push(`let ${binding.name} = ${name};`);
        if (type.k === 'pattern') {
          prologue.push(`let ${binding.name}: TextPattern = ${binding.name}.into();`);
          binding.own = 'place';
        } else if (initializer && type.k === 'opt' && !this.isEmptyObject(initializer)) {
          const inside = this.expression(initializer, type.of);
          binding.t = type.of;
          const code = this.borrowed(inside);
          this.hasNoNull(target);
          const isOther = t.key(inside.t) !== t.key(type.of);
          if (isOther && !(inside.t.k === 'struct' && type.of.k === 'struct')) throw new Review(initializer, `${inside.t.text ?? inside.t.k} where ${type.of.text ?? type.of.k} goes`);
          // One made here has to last as long as what borrows it. A constant list has texts of its own kind.
          const isMade = isOther || code.startsWith('&') && (!!inside.elements || !/^&[\w.:]+$/.test(code));
          // It's made only when none is given, as in JavaScript.
          if (isMade) prologue.push(`let ${binding.name}_;\nlet ${binding.name} = if let Some(given_) = ${binding.name} {\ngiven_\n} else {\n${binding.name}_ = ${this.coerced(inside, type.of, initializer)};\n&${binding.name}_\n};`);
          else prologue.push(`let ${binding.name} = ${this.orDefault(binding.name, inside, code, initializer)};`);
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

  /** `given`, or its default, which is worked out only when there is none, as in JavaScript. */
  orDefault(given, inside, code, node) {
    if (inside.constant || /^&?[\w.:]+$/.test(code)) return `${given}.unwrap_or(${this.alone(code)})`;
    const waits = (one) => this.ts.isAwaitExpression(one) || (!this.ts.isFunctionLike(one) && !!this.ts.forEachChild(one, (inner) => waits(inner) || undefined));
    if (waits(node)) return `match ${given} {\nSome(given_) => given_,\nNone => ${this.alone(code)},\n}`;
    return `${given}.unwrap_or_else(|| ${this.still(this.alone(code), node)})`;
  }

  /** Rust has one nothing, and a default isn't for a null. */
  hasNoNull(target) {
    const types = this.checker.getTypeAtLocation(target).getTypes?.() ?? [];
    if (types.some(({flags}) => flags & this.ts.TypeFlags.Null)) throw new Review(target, 'a default beside null');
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
    this.name(item, constant(item.source));
    if (!(list.flags & ts.NodeFlags.Const)) return this.stateItem(item, initializer, type);
    if (ts.isNewExpression(initializer) && initializer.expression.getText() === 'Map') return this.mapItem(item, initializer);
    if (ts.isObjectLiteralExpression(initializer) && this.tableItem(item, initializer)) return;
    // What a tuple leaves out has a type of its own.
    const isShort = type.k === 'tuple' && ts.isArrayLiteralExpression(initializer) && initializer.elements.length < type.of.length;
    const inside = this.expression(initializer, isShort ? type : undefined);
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
    } else if (inside.t.k === 'vec' && inside.t.of.k === 'num' && inside.constant) {
      item.code = `${documented}pub(crate) const ${item.name}: [f64; ${inside.length}] = ${inside.code};`;
      item.value.elements = 'num';
    } else {
      this.name(item, local(item.source));
      item.value.call = true;
      const type = this.spell('owned', inside.t, initializer);
      let code = this.coerced(inside, inside.t, initializer);
      // A module works its constants out once: a name made from the clock is the same in the whole test.
      if (item.calls.some((call) => call.item.function) || /\b(now|today)\(/.test(unquoted(code))) code = `thread_local! {\nstatic VALUE: ${type} = ${code};\n}\nVALUE.with(Clone::clone)`;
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
    this.name(item, local(item.source));
    item.table = new Map(entries);
    const type = first[1].t.k === 'num' ? 'f64' : first[1].own === 'ref' ? "&'static str" : 'String';
    const arms = entries.map(([name, entry]) => `${string(name)} => ${entry.code},`).join('\n');
    item.value = {t: first[1].t, own: first[1].own};
    item.code = `${this.documentation(item.declaration)}pub(crate) fn ${item.name}(name_: &str) -> ${type} {\nmatch name_ {\n${arms}\nother_ => panic!("${item.source} has no {other_}"),\n}\n}`;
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
    return this.branch(node).code;
  }

  /** An `if`, or what is left of it when its condition is known here: then it's not `whole`. */
  branch(node) {
    if (this.isInstallGuard(node)) {
      this.drop(node, 'the app is already installed: each test starts with it new');
      return {code: ''};
    }
    const condition = this.condition(node.expression);
    if (condition.fixed !== undefined) {
      const [taken, left] = condition.fixed ? [node.thenStatement, node.elseStatement] : [node.elseStatement, node.thenStatement];
      if (left) this.drop(left, condition.why ?? 'never runs');
      return {code: taken ? this.ts.isBlock(taken) && taken.statements.some((one) => this.ts.isVariableStatement(one)) ? `{\n${this.block(taken)}\n}` : this.block(taken) : ''};
    }
    const then = this.block(node.thenStatement);
    const other = node.elseStatement;
    const {code, whole} = !other ? {} : this.ts.isIfStatement(other) ? this.branch(other) : {code: this.block(other)};
    const otherwise = whole ? ` else ${code}` : code ? ` else {\n${code}\n}` : '';
    return {code: `if ${condition.code} {\n${then}\n}${otherwise}`, whole: true};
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
      if (ts.isArrowFunction(parent) || ts.isFunctionExpression(parent)) return !this.ctx.item.goesOn && ts.isCallExpression(parent.parent) && parent.parent.expression.getText() === 'test';
      // Inside another `try`, what catches the failure or cleans after it comes later.
      if (!ts.isBlock(parent) && !ts.isIfStatement(parent)) return false;
    }
  }

  /** Whether a method of the API closes its client: with something to close, it's one like the rest. */
  closes(name, call) {
    return name === 'close' && !call.arguments.length;
  }

  /** What a method of the API does, by its name: `removes`, `reads`, or something else. */
  kindOf(name) {
    const [word] = snake(name).split('_');
    if (REMOVES.has(word) || this.profile.clean_start?.includes(name)) return 'removes';
    return READS.has(word) ? 'reads' : undefined;
  }

  /**
   * Whether all that `node` does is to clean: `data` if it removes what the test made, or `session`
   * if it only closes the client of the API. What it reads on the way is for that. Anything that is
   * not known to be harmless is not cleaning.
   */
  onlyCleans(node) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    const does = new Set();
    // What later code can see, if there's any.
    let shows = false;
    const visit = (one) => {
      if (this.isKnown(one) === false || this.leaves(one, node) || this.assigns(one, node)) return true;
      if ([K.NewExpression, K.DeleteExpression, K.YieldExpression, K.TaggedTemplateExpression].includes(one.kind)) return true;
      // A name of the block may stand for a list from outside.
      if (this.changed(one)) shows = true;
      if (ts.isCallExpression(one)) {
        const callee = this.bare(one.expression);
        // A function that is only named here does something else.
        if (one.arguments.some((given) => this.isNamedFunction(given))) return true;
        if (ts.isIdentifier(callee)) {
          const {text} = callee;
          if (this.types.data.includes(text)) does.add(this.typeAt(one).k === 'data' ? 'closes' : this.kindOf(text));
          else if (this.profile.clean_start?.includes(text)) does.add('closes');
          else return true;
        } else if (!ts.isPropertyAccessExpression(callee)) return true;
        else if (callee.name.text !== 'catch') {
          const on = this.kindAt(callee.expression);
          if (on === 'data') does.add(this.closes(callee.name.text, one) ? 'closes' : this.kindOf(callee.name.text));
          else if (!['str', 'num', 'vec'].includes(on)) return true;
        }
      }
      return ts.forEachChild(one, visit);
    };
    if (visit(node) || does.has(undefined)) return undefined;
    if (does.has('removes')) return 'data';
    return does.has('closes') && !does.has('reads') && !shows ? 'session' : undefined;
  }

  isNamedFunction(node) {
    const bare = this.bare(node);
    if (this.ts.isFunctionLike(bare)) return false;
    const type = this.checker.getTypeAtLocation(bare);
    return this.checker.getNonNullableType(type).getCallSignatures().length > 0 && !this.types.external(type.getSymbol());
  }

  /** Whether a statement is one of those that a cleanup is made of. Nothing if it isn't a statement. */
  isKnown(node) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    if (ts.isFunctionDeclaration(node) || ts.isClassDeclaration(node)) return false;
    if (node.kind < K.FirstStatement || node.kind > K.LastStatement) return undefined;
    // Without a declaration, it gives another value to a variable.
    if (ts.isForOfStatement(node)) return ts.isVariableDeclarationList(node.initializer);
    return [K.VariableStatement, K.ExpressionStatement, K.EmptyStatement, K.IfStatement, K.TryStatement, K.ReturnStatement, K.BreakStatement, K.ContinueStatement].includes(node.kind);
  }

  /** Whether `node` goes out of a `finally` block, which also hides the failure that it was to tell. */
  leaves(node, block) {
    const {ts} = this;
    if (!ts.isTryStatement(block.parent) || block.parent.finallyBlock !== block) return false;
    if (ts.isReturnStatement(node)) return this.scopeOf(node) === this.scopeOf(block);
    if (!ts.isBreakStatement(node) && !ts.isContinueStatement(node)) return false;
    let one = node;
    while (one !== block && !ts.isForOfStatement(one)) one = one.parent;
    return one === block || !!node.label;
  }

  /** Whether `node` changes a variable, or a field, that is declared out of `block`. */
  assigns(node, block) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    let target;
    if (ts.isBinaryExpression(node) && node.operatorToken.kind >= K.FirstAssignment && node.operatorToken.kind <= K.LastAssignment) target = node.left;
    else if ((ts.isPostfixUnaryExpression(node) || ts.isPrefixUnaryExpression(node)) && [K.PlusPlusToken, K.MinusMinusToken].includes(node.operator)) target = node.operand;
    return !!target && this.isOuter(target, block);
  }

  isOuter(target, block) {
    const {ts} = this;
    const symbol = ts.isIdentifier(target) ? this.symbol(target) : undefined;
    const from = symbol && ts.declaration(symbol);
    return !from || from.getSourceFile() !== block.getSourceFile() || from.pos < block.pos || from.end > block.end;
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
    return {code, name: name && new RegExp(`\\b${name}\\b`).test(unquoted(code)) ? name : undefined};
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
    if (!ts.isVariableDeclarationList(node.initializer)) throw new Review(node, 'a loop that gives its values to a variable from outside');
    const [declaration] = node.initializer.declarations;
    const bare = this.bare(node.expression);
    if (ts.isCallExpression(bare) && ts.isPropertyAccessExpression(bare.expression) && bare.expression.name.text === 'entries') {
      const list = this.expression(bare.expression.expression);
      if (list.t.k !== 'vec') throw new Review(node, 'a loop over entries');
      const names = ['_', '_'];
      for (const {name, index} of this.elementsOf(declaration.name)) {
        if (index > 1) throw new Review(node, 'a loop over entries');
        names[index] = local(name.text);
        ctx.bindings.set(this.symbol(name), index ? {name: names[1], t: list.t.of, own: this.lent(list.t.of)} : {name: names[0], t: t.num, own: 'copy', int: true});
      }
      const one = names[1] !== '_' && t.copies(list.t.of) ? `&${names[1]}` : names[1];
      const [each, from] = names[0] === '_' ? [one, 'iter()'] : [`(${names[0]}, ${one})`, 'iter().enumerate()'];
      return `for ${each} in ${this.atom(list)}.${from} {\n${this.loop(node.statement)}\n}`;
    }
    const list = this.expression(node.expression);
    if (list.t.k === 'str' && ts.isIdentifier(declaration.name)) {
      const name = local(declaration.name.text);
      ctx.bindings.set(this.symbol(declaration.name), {name, t: t.str, own: 'place'});
      return `for ${name} in ${this.atom(list)}.chars().map(String::from) {\n${this.loop(node.statement)}\n}`;
    }
    if (list.t.k !== 'vec') throw new Review(node, `a loop over ${list.t.text ?? list.t.k}`);
    const literal = !(list.variable && list.elements !== 'str') && (list.elements || list.own === 'own');
    const one = {t: list.t.of, own: list.elements === 'str' || (!literal && list.t.of.k !== 'opt') ? 'ref' : 'place'};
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
    const [declaration] = node.initializer.declarations ?? [];
    if (list.t.k !== 'vec' || !declaration || !this.ts.isIdentifier(declaration.name)) throw new Review(node, 'tests made in a loop');
    const name = local(declaration.name.text);
    this.ctx.bindings.set(this.symbol(declaration.name), {name, t: list.t.of, own: list.elements === 'str' ? 'ref' : 'place'});
    return `let ${name} = ${this.atom(list)}[${position}]${list.elements === 'str' || t.copies(list.t.of) ? '' : '.clone()'};\n`;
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
      const kind = ts.isBinaryExpression(limit) && limit.operatorToken.kind;
      const whole = kind === ts.SyntaxKind.LessThanEqualsToken;
      if ((!whole && kind !== ts.SyntaxKind.LessThanToken) || limit.left.getText() !== declaration.name.getText()) throw new Review(node, 'a loop with another condition');
      range = `${start}${this.end(this.expression(limit.right), whole)}`;
    }
    ctx.bindings.set(symbol, {name, t: t.num, own: 'copy', int: true});
    const stop = more ? this.condition(more) : undefined;
    const guard = stop ? `if !(${stop.code}) {\nbreak;\n}\n` : '';
    const body = guard + this.loop(node.statement);
    const bare = unquoted(body);
    const used = new RegExp(`\\b${name}\\b`).test(bare);
    const typed = /^\d+\.\.=?\d*$/.test(range) && used ? range.replace(/^(\d+)/, '$1_usize') : range;
    const end = limit || /\bbreak;/.test(bare) ? '' : '\nunreachable!()';
    return `for ${used ? name : '_'} in ${typed} {\n${body}\n}${end}`;
  }

  /** The end of a range that counts below `to`, or up to it if it's `whole`. One below 0 leaves it empty. */
  end(to, whole) {
    if (to.int) return `${whole ? '..=' : '..'}${this.atom(to)}`;
    const {literal} = to;
    if (literal !== undefined) return whole && Number.isInteger(literal) && literal >= 0 ? `..=${literal}` : `..${Math.max(0, whole ? Math.floor(literal) + 1 : Math.ceil(literal))}`;
    return whole ? `..(f64::floor(${this.float(to)}) + 1.0) as usize` : `..f64::ceil(${this.float(to)}) as usize`;
  }

  /** Whether `root` changes a variable: gives it another value or, with `inside`, only changes its list. */
  isAssigned(symbol, root, inside = false) {
    const {ts} = this;
    let found = false;
    const visit = (node) => {
      if (found) return;
      const target = ts.isBinaryExpression(node) && node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment && node.operatorToken.kind <= ts.SyntaxKind.LastAssignment
        ? node.left
        : (ts.isPostfixUnaryExpression(node) || ts.isPrefixUnaryExpression(node)) && [ts.SyntaxKind.PlusPlusToken, ts.SyntaxKind.MinusMinusToken].includes(node.operator) ? node.operand : undefined;
      if (!inside && target && ts.isIdentifier(target) && this.symbol(target) === symbol) found = true;
      else if (this.changed(node) && this.symbol(this.changed(node)) === symbol) found = true;
      else ts.forEachChild(node, visit);
    };
    visit(root);
    return found;
  }

  /** What a method is called on: the kind of a value, or of the one inside when it may not be there. */
  kindAt(node) {
    const type = this.typeAt(node);
    return type.k === 'opt' ? type.of.k : type.k;
  }

  /** The list that a call changes. */
  changed(node) {
    const {ts} = this;
    const callee = ts.isCallExpression(node) && this.bare(node.expression);
    if (!callee || !ts.isPropertyAccessExpression(callee) || !CHANGES.has(callee.name.text)) return undefined;
    const list = this.bare(callee.expression);
    return this.kindAt(list) === 'vec' ? list : undefined;
  }

  /** Whether `node` makes a list, which nothing else has: Rust copies any other, and JavaScript shares it. */
  isFresh(node) {
    const {ts} = this;
    const bare = this.bare(node);
    const list = this.changed(bare);
    return list ? this.isFresh(list) : ts.isCallExpression(bare) || ts.isAwaitExpression(bare) || ts.isArrayLiteralExpression(bare);
  }

  /** Whether a use of a value asks if it is there. */
  asks(node) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    let one = node;
    while (one.parent && this.bare(one.parent) === node) one = one.parent;
    const {parent} = one;
    if (!parent) return false;
    if (ts.isPrefixUnaryExpression(parent)) return parent.operator === K.ExclamationToken;
    if (ts.isBinaryExpression(parent)) {
      const kind = parent.operatorToken.kind;
      // The other side gives the value of the whole.
      if ([K.AmpersandAmpersandToken, K.BarBarToken, K.QuestionQuestionToken].includes(kind)) return parent.left === one || this.asks(parent);
      const other = this.bare(parent.left === one ? parent.right : parent.left);
      // What is not in a list is undefined, not null.
      const strict = kind === K.EqualsEqualsEqualsToken || kind === K.ExclamationEqualsEqualsToken;
      if (!strict && kind !== K.EqualsEqualsToken && kind !== K.ExclamationEqualsToken) return false;
      return other.getText() === 'undefined' || (!strict && other.kind === K.NullKeyword);
    }
    if (ts.isConditionalExpression(parent)) return parent.condition === one || this.asks(parent);
    if (ts.isIfStatement(parent) || ts.isWhileStatement(parent) || ts.isDoStatement(parent)) return parent.expression === one;
    if (ts.isPropertyAccessExpression(parent) || ts.isElementAccessExpression(parent)) return parent.expression === one && !!parent.questionDotToken;
    if (!ts.isCallExpression(parent) || parent.expression.getText() !== 'expect' || parent.arguments[0] !== one) return false;
    let matcher = parent.parent;
    if (ts.isPropertyAccessExpression(matcher) && matcher.name.text === 'not') matcher = matcher.parent;
    return ts.isPropertyAccessExpression(matcher) && ['toBeDefined', 'toBeTruthy'].includes(matcher.name.text);
  }

  /** Whether the code of `node` names the variable. */
  names(symbol, node) {
    const {ts} = this;
    return (ts.isIdentifier(node) && this.symbol(node) === symbol) || !!ts.forEachChild(node, (child) => this.names(symbol, child) || undefined);
  }

  /** Where the code of `root` names the variable. */
  namesOf(symbol, root) {
    const {ts} = this;
    const found = [];
    const visit = (one) => {
      if (ts.isIdentifier(one) && this.symbol(one) === symbol) found.push(one);
      ts.forEachChild(one, (child) => void visit(child));
    };
    visit(root);
    return found;
  }

  /** The end of the last use of a function kept in a variable, also by another one that calls it, or of the loop around it. */
  lastUse(symbol, from, scope) {
    const {ts} = this;
    let last = from.end;
    for (const one of this.namesOf(symbol, scope)) {
      if (one.pos < from.end) continue;
      // Called, or given to a call, it's lent until the call ends.
      last = Math.max(last, ts.isCallExpression(one.parent) ? one.parent.end : one.end);
      for (let up = one.parent; up && up !== scope; up = up.parent) {
        if ((ts.isForStatement(up) || ts.isForOfStatement(up) || ts.isForInStatement(up) || ts.isWhileStatement(up) || ts.isDoStatement(up)) && up.pos > from.end) last = Math.max(last, up.end);
        // A function written there holds it whole, until the end of the call that takes it.
        if (ts.isFunctionLike(up) && up.pos > from.end) last = Math.max(last, ts.isCallExpression(up.parent) ? up.parent.end : up.end);
        if (ts.isVariableDeclaration(up) && ts.isIdentifier(up.name) && up.initializer && ts.isFunctionLike(this.bare(up.initializer))) last = Math.max(last, this.lastUse(this.symbol(up.name), up, scope));
      }
    }
    return last;
  }

  /** What keeps the list named in `node`, if it isn't only read there: a variable, another list, or the function that gives it. */
  keeper(node, type = this.typeAt(node)) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    // The list itself, also when it may not be there.
    const isIt = (one) => {
      const of = this.typeAt(one);
      return t.key(of.k === 'opt' ? of.of : of) === t.key(type);
    };
    for (let one = node, up = node.parent; up; one = up, up = up.parent) {
      // Taking a list apart gives what is in it.
      if (ts.isVariableDeclaration(up)) return up.initializer === one && !(ts.isArrayBindingPattern(up.name) && isIt(one)) ? up : undefined;
      if (this.bare(up) !== up || ts.isAwaitExpression(up) || ts.isArrayLiteralExpression(up) || ts.isObjectLiteralExpression(up)) continue;
      if (ts.isPropertyAssignment(up) || ts.isShorthandPropertyAssignment(up)) continue;
      if (ts.isSpreadAssignment(up) && this.isSpread(up, type)) continue;
      if (ts.isConditionalExpression(up) && up.condition !== one) continue;
      if (ts.isBinaryExpression(up)) {
        const kind = up.operatorToken.kind;
        if (kind === K.EqualsToken) return up.right === one ? up : undefined;
        if ([K.QuestionQuestionToken, K.BarBarToken].includes(kind) || (kind === K.AmpersandAmpersandToken && up.right === one)) continue;
        return undefined;
      }
      // What has the list inside, read to get it.
      if ((ts.isPropertyAccessExpression(up) || ts.isElementAccessExpression(up)) && up.expression === one && !isIt(one) && t.has(this.typeAt(up), type)) continue;
      // What these give has the same lists inside.
      if (ts.isPropertyAccessExpression(up) && up.expression === one && ts.isCallExpression(up.parent) && up.parent.expression === up && !isIt(one)
        && (['entries', 'filter', 'find', 'get', 'slice'].includes(up.name.text) || (up.name.text === 'map' && this.givesEach(up.parent.arguments[0], type)))) continue;
      // reverse() gives the list itself.
      if (ts.isPropertyAccessExpression(up) && up.name.text === 'reverse' && ts.isCallExpression(up.parent) && up.parent.expression === up) continue;
      if (ts.isCallExpression(up) && up.expression === one && one !== node) continue;
      // Each turn has the list that is inside another.
      if (ts.isForOfStatement(up) && up.expression === one && !isIt(one)) return up;
      if (ts.isReturnStatement(up) || (ts.isArrowFunction(up) && up.body === one)) return ts.isReturnStatement(up) ? this.scopeOf(up) : up;
      if (ts.isCallExpression(up) && up.arguments.includes(one)) {
        const callee = this.bare(up.expression);
        if (ts.isPropertyAccessExpression(callee) && ['push', 'set', 'unshift'].includes(callee.name.text)) return up;
        if (!ts.isIdentifier(callee)) return undefined;
        const kept = this.givesBack(callee, up.arguments.indexOf(one), type);
        if (kept === 'outside') return up;
        if (kept && t.has(this.typeAt(up), type)) continue;
      }
      return undefined;
    }
    return undefined;
  }

  /** Whether an object that takes the fields of another has a list of it, which no later field takes the place of. */
  isSpread(spread, type) {
    const {properties} = spread.parent;
    const later = properties.slice(properties.indexOf(spread) + 1).map((one) => one.name?.text);
    const from = this.typeAt(spread.expression);
    const fields = (from.k === 'opt' ? from.of : from).fields;
    return !fields || fields.some((field) => t.has(field.t, type) && !later.includes(field.name));
  }

  /** Whether what `one` names may have a list of the type inside: of a Map, it's what its get() gives. */
  mayHave(one, type) {
    const {ts} = this;
    const get = ts.isPropertyAccessExpression(one.parent) && one.parent.expression === one && one.parent.name.text === 'get' ? one.parent.parent : undefined;
    return t.has(this.typeAt(one), type) || (!!get && ts.isCallExpression(get) && t.has(this.typeAt(get), type));
  }

  /** The function of the suite that a call names. */
  codeOf(callee) {
    const {ts} = this;
    const declared = ts.declaration(this.symbol(callee));
    const code = declared && ts.isVariableDeclaration(declared) && declared.initializer ? this.bare(declared.initializer) : declared;
    return code && ts.isFunctionLike(code) ? code : undefined;
  }

  /** The variables that a pattern declares and that may have a list of the type inside. */
  namesIn(pattern, type) {
    const {ts} = this;
    if (ts.isIdentifier(pattern)) return t.has(this.typeAt(pattern), type) ? [pattern] : [];
    return pattern.elements.flatMap((element) => (element.name ? this.namesIn(element.name, type) : []));
  }

  /** Where the list named in `one` ends inside `code`, through the variables of the function that keep it: `code`, when the function gives it, `outside`, when something of others has it, or what else keeps it. */
  ends(one, code, type, within = []) {
    const {ts} = this;
    const keeper = this.keeper(one, type);
    if (!keeper || keeper === code) return keeper ? [code] : [];
    if (ts.isFunctionLike(keeper)) {
      const call = keeper.parent;
      const kept = ts.isVariableDeclaration(call) && ts.isIdentifier(call.name) && !within.includes(this.symbol(call.name)) ? call.name : undefined;
      // One kept in a variable gives it where it's called.
      if (kept) return this.namesOf(this.symbol(kept), code).filter((each) => each !== kept).flatMap((each) =>
        ts.isCallExpression(each.parent) && each.parent.expression === each ? this.ends(each.parent, code, type, [...within, this.symbol(kept)]) : [keeper]);
      return ts.isCallExpression(call) && call.arguments.includes(keeper) && !t.has(this.typeAt(call), type) ? [] : [keeper];
    }
    let pattern;
    if (ts.isVariableDeclaration(keeper)) pattern = keeper.name;
    else if (ts.isForOfStatement(keeper)) pattern = ts.isVariableDeclarationList(keeper.initializer) ? keeper.initializer.declarations[0].name : undefined;
    else {
      let to = ts.isBinaryExpression(keeper) ? keeper.left : this.bare(keeper.expression).expression;
      while (to && !ts.isIdentifier(to)) to = to.expression;
      const at = to && ts.declaration(this.symbol(to));
      // A helper stores it, or it's put in what the function took or has from outside.
      if (!at || !ts.isVariableDeclaration(at) || at.pos < code.pos || at.end > code.end || at.getSourceFile() !== code.getSourceFile()) return ['outside'];
      pattern = at.name;
    }
    if (!pattern) return [keeper];
    return this.namesIn(pattern, type).filter((name) => !within.includes(this.symbol(name))).flatMap((name) =>
      this.namesOf(this.symbol(name), code).filter((each) => each !== name).flatMap((each) => this.ends(each, code, type, [...within, this.symbol(name)])));
  }

  /** Whether a function of the suite gives a list that it takes from outside, and doesn't make. */
  givesOthers(callee, type) {
    const {ts} = this;
    const code = this.codeOf(callee);
    if (!code || this.giving?.includes(code)) return false;
    const before = this.giving;
    this.giving = [...(before ?? []), code];
    const visit = (one) => (ts.isIdentifier(one) && this.isOther(one, code, type)) || !!ts.forEachChild(one, (child) => visit(child) || undefined);
    try {
      return !!code.body && visit(code.body);
    } finally {
      this.giving = before;
    }
  }

  /** Whether `one`, in what `code` gives, is a list declared outside, or a call that gives one. */
  isOther(one, code, type) {
    const {ts} = this;
    if (ts.isCallExpression(one.parent) && one.parent.expression === one) return this.ends(one.parent, code, type).includes(code) && this.givesOthers(one, type);
    const declared = ts.declaration(this.symbol(one));
    return !!declared && (ts.isVariableDeclaration(declared) || declared.kind === ts.SyntaxKind.Parameter) && (declared.pos < code.pos || declared.end > code.end || declared.getSourceFile() !== code.getSourceFile()) && this.mayHave(one, type) && this.ends(one, code, type).includes(code);
  }

  /** Whether the function given to map() gives a list that each one has inside. */
  givesEach(given, type) {
    const code = given && this.bare(given);
    if (!code || this.ts.isIdentifier(code)) return !!code && !!this.givesBack(code, 0, type);
    const name = this.ts.isFunctionLike(code) && code.parameters[0]?.name;
    return !!name && this.namesIn(name, type).some((each) => this.namesOf(this.symbol(each), code).some((one) => one !== each && this.ends(one, code, type, [this.symbol(each)]).length > 0));
  }

  /** Whether a function of the suite may keep, or give back, the list that it takes in a place: `outside`, when a variable of others has it. */
  givesBack(callee, index, type) {
    const code = this.codeOf(callee);
    const name = code?.parameters[index]?.name;
    if (!name || this.giving?.includes(code)) return !this.giving?.includes(code);
    const before = this.giving;
    this.giving = [...(before ?? []), code];
    try {
      const ends = this.namesIn(name, type).flatMap((each) => this.namesOf(this.symbol(each), code).filter((one) => one !== each).flatMap((one) => this.ends(one, code, type, [this.symbol(each)])));
      return ends.includes('outside') ? 'outside' : ends.length > 0;
    } finally {
      this.giving = before;
    }
  }

  /** Where something keeps the list named in `node`: there, or where a function kept in a variable, which gives it, is called. */
  placesOf(node, change, type, scope, within = []) {
    const {ts} = this;
    let keeper = this.keeper(node, type);
    const inner = this.scopeOf(node);
    if (keeper && keeper !== inner && inner !== scope && !(change.pos >= inner.pos && change.end <= inner.end)) {
      // Variables of a function that ended keep nothing, but for what it gave.
      const ends = this.ends(node, inner, type);
      if (!ends.length) return [];
      if (ends.every((end) => end === inner)) keeper = inner;
    }
    const kept = keeper && keeper !== scope && ts.isFunctionLike(keeper) && ts.isVariableDeclaration(keeper.parent) && ts.isIdentifier(keeper.parent.name) ? keeper.parent.name : undefined;
    if (kept && !within.includes(kept)) return this.namesOf(this.symbol(kept), scope).filter((one) => one !== kept).flatMap((one) =>
      ts.isCallExpression(one.parent) && one.parent.expression === one ? this.placesOf(one.parent, change, type, scope, [...within, kept]) : [{one, keeper: one.parent}]);
    // What a call gives has no list of a function that it only reads, as poll() does.
    const call = keeper && keeper !== scope && ts.isFunctionLike(keeper) && ts.isCallExpression(keeper.parent) ? keeper.parent : undefined;
    if (call && call.arguments.includes(keeper) && !t.has(this.typeAt(call), type)) return [];
    if (keeper) return [{one: node, keeper}];
    // Given to a call beside the function that changes it.
    for (let one = node, up = node.parent; within.length && up && up !== scope; one = up, up = up.parent)
      if (ts.isCallExpression(up) && up.arguments.includes(one) && change.pos >= up.pos && change.end <= up.end && t.has(this.typeAt(one), type) && !this.makesList(one)) return [{one: node, keeper: up}];
    return [];
  }

  /** Whether the statement `other`, which gives the variable another list, always runs between `one`, where something keeps it, and the change. */
  parts(other, one, change, scope) {
    const {ts} = this;
    if (!ts.isExpressionStatement(other) || [other, one, change].some((each) => this.scopeOf(each) !== scope)) return false;
    const within = (inside, root) => inside.pos >= root.pos && inside.end <= root.end;
    for (let up = change.parent; up && up !== scope; up = up.parent)
      if ((ts.isForStatement(up) || ts.isForOfStatement(up) || ts.isForInStatement(up) || ts.isWhileStatement(up) || ts.isDoStatement(up)) && within(one, up) && !within(other, up)) return false;
    const block = other.parent;
    if (!block.statements) return false;
    // Before the change, in what has it.
    if (other.end <= change.pos && within(change, block)) return !(one.pos >= other.end && one.end <= change.pos);
    // After it's kept, with nothing that may leave before, as an error leaves a try.
    for (let up = block; up && up !== scope; up = up.parent) if (up.parent?.tryBlock === up && !within(change, up)) return false;
    const at = block.statements.find((statement) => within(one, statement));
    const leaves = (inside) => ts.isContinueStatement(inside) || ts.isBreakStatement(inside) || !!ts.forEachChild(inside, (child) => leaves(child) || undefined);
    return !!at && at.end <= other.pos && !(change.pos >= one.end && change.end <= other.pos) && !block.statements.some((between) => between.pos >= at.pos && between.end <= other.pos && leaves(between));
  }

  /** Asks that nothing else keeps a list that changes: Rust gives the other one a copy, and JavaScript the same list. */
  changesAlone(node) {
    const {ts} = this;
    const symbol = this.symbol(this.bare(this.bare(node.expression).expression));
    const declared = symbol && ts.declaration(symbol);
    if (!declared || !ts.isVariableDeclaration(declared)) return;
    const scope = this.scopeOf(declared);
    const review = () => new Review(node, 'a change to a list that something else keeps', {call: `list.${this.bare(node.expression).name.text}`});
    // The list may be one that another variable has.
    const type = this.typeAt(this.bare(this.bare(node.expression).expression));
    const isKept = (one, to) => ts.isIdentifier(one) && this.symbol(one) !== symbol && (ts.isCallExpression(one.parent) && one.parent.expression === one
      ? this.keeper(one.parent, type) === to && this.givesOthers(one, type)
      : this.mayHave(one, type) && this.keeper(one, type) === to);
    const visit = (one, to) => isKept(one, to) || !!ts.forEachChild(one, (child) => visit(child, to) || undefined);
    if (declared.initializer && visit(declared.initializer, declared)) throw review();
    const given = this.namesOf(symbol, scope).map((one) => one.parent).filter((up) => ts.isBinaryExpression(up) && up.operatorToken.kind === ts.SyntaxKind.EqualsToken && this.symbol(this.bare(up.left)) === symbol);
    if (given.some((up) => visit(up.right, up))) throw review();
    for (const {one, keeper} of this.namesOf(symbol, scope).filter((one) => one !== declared.name).flatMap((one) => this.placesOf(one, node, type, scope))) {
      // What the function itself gives, it gives at its end.
      if (keeper === scope) continue;
      // From the statement that gives the variable another list, it's no longer the one kept.
      if (given.some((up) => !this.namesOf(symbol, up.right).some((each) => this.keeper(each, type) === up) && this.parts(up.parent, one, node, scope))) continue;
      let last = this.bare(this.bare(node.expression).expression) === one ? one.end : node.end;
      for (let up = node.parent; up && up !== scope; up = up.parent) {
        const isLoop = ts.isForStatement(up) || ts.isForOfStatement(up) || ts.isForInStatement(up) || ts.isWhileStatement(up) || ts.isDoStatement(up);
        // A loop that makes the list each time doesn't come back to it.
        if (isLoop && one.pos >= up.pos && !(declared.pos >= up.pos && declared.end <= up.end)) last = Math.max(last, up.end);
        if (!ts.isFunctionLike(up)) continue;
        const kept = up.parent && ts.isVariableDeclaration(up.parent) && ts.isIdentifier(up.parent.name) ? up.parent : undefined;
        last = Math.max(last, kept ? this.lastUse(this.symbol(kept.name), kept, scope) : up.parent.end);
      }
      if (last > one.end) throw review();
    }
  }

  /** Asks that nothing else uses what a function changes, or changes what it reads, until its last use: Rust lends it for all that time. */
  isHeldAlone(symbol, node, {holds}) {
    const scope = this.scopeOf(node.parent);
    const last = this.lastUse(symbol, node, scope);
    for (const [held, isChanged] of holds) {
      for (const one of this.namesOf(held, scope)) {
        if (one.pos < node.end || one.end > last) continue;
        if (isChanged || this.isAssigned(held, one.parent) || this.changed(one.parent.parent) === one) throw new Review(one, 'a variable that a function still holds');
      }
    }
  }

  /** Whether the function of `node` asks if the variable is there. */
  isAsked(symbol, node) {
    const {ts} = this;
    const visit = (one) => (ts.isIdentifier(one) && one.parent !== node && this.symbol(one) === symbol && this.asks(one)) || !!ts.forEachChild(one, (child) => visit(child) || undefined);
    return visit(this.scopeOf(node));
  }

  declare(node, list) {
    const {ts, ctx} = this;
    const constant = !!(list.flags & ts.NodeFlags.Const);
    ctx.declared.add(node);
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
        this.isHeldAlone(symbol, initializer, closure);
        ctx.bindings.set(symbol, {name, t: closure.t, own: 'place', closure: true, mutates: closure.mutates, holds: closure.holds});
        return `let ${closure.mutates ? 'mut ' : ''}${name} = ${closure.code};`;
      }
      const mutable = !constant && this.isAssigned(symbol, this.scopeOf(node));
      if (!initializer) {
        ctx.bindings.set(symbol, {name, t: declared, own: 'place', changes: true, mutable: true});
        return `let mut ${name}: ${this.spell('owned', declared, node)} = ${declared.k === 'opt' ? 'None' : 'Default::default()'};`;
      }
      if (declared?.k === 'mobile' || this.typeAt(node.name).k === 'mobile') {
        this.areGiven(initializer);
        ctx.bindings.set(symbol, {name, t: t.mobile, own: 'ref'});
        return '';
      }
      const maybe = constant && ts.isElementAccessExpression(initializer) && this.isAsked(symbol, node);
      const inside = this.settled(maybe ? this.element(initializer, true) : this.expression(initializer, declared));
      if (initializer !== node.initializer) this.keepsNull(node.initializer, inside);
      const isOther = declared && (declared.k !== inside.t.k || (declared.k === 'tuple' && this.isOtherList(inside.t, declared)));
      if (constant && !isOther) {
        const reference = inside.own === 'ref' && !['loc'].includes(inside.t.k);
        const own = t.copies(inside.t) ? 'copy' : reference ? 'ref' : 'place';
        const grows = inside.t.k === 'vec' && this.isAssigned(symbol, this.scopeOf(node));
        // It keeps the type that its code has.
        const kept = reference || inside.int || (inside.elements && !grows);
        const code = kept ? inside.code : this.own(inside);
        if (inside.t.k === 'unknown') throw new Review(node, `a value of type ${inside.t.text}`);
        this.spell('owned', inside.t, node);
        ctx.bindings.set(symbol, {name, t: inside.t, own, maybe, missing: inside.missing, int: inside.int, elements: grows ? undefined : inside.elements, changes: grows && this.isFresh(initializer)});
        return `let ${grows ? 'mut ' : ''}${name} = ${this.alone(code)};`;
      }
      if (declared.k === 'unknown') throw new Review(node, `a value of type ${declared.text}`);
      ctx.bindings.set(symbol, {name, t: declared, own: t.copies(declared) ? 'copy' : 'place', changes: this.isFresh(initializer), mutable});
      return `let ${mutable ? 'mut ' : ''}${name}: ${this.spell('owned', declared, node)} = ${this.alone(this.coerced(inside, declared, initializer))};`;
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

  /** What a pattern takes of a list, by its position. */
  elementsOf(pattern) {
    const {ts} = this;
    const wrong = () => new Review(pattern, 'a list taken apart in another way');
    if (!ts.isArrayBindingPattern(pattern)) throw wrong();
    return [...pattern.elements].flatMap(({name, initializer, dotDotDotToken}, index) => {
      if (!name) return [];
      if (initializer || dotDotDotToken || !ts.isIdentifier(name)) throw wrong();
      return [{name, index}];
    });
  }

  takeApart(node) {
    const {ts, ctx} = this;
    const {name: pattern, initializer} = node;
    const type = this.typeAt(initializer);
    if (type.k === 'mobile') {
      this.areGiven(initializer);
      return '';
    }
    const inside = this.settled(this.expression(initializer));
    if (ts.isArrayBindingPattern(pattern)) {
      if (inside.t.k !== 'vec' && inside.t.k !== 'tuple') throw new Review(node, `taking apart ${inside.t.text ?? inside.t.k}`);
      const elements = this.elementsOf(pattern);
      const list = `${local(elements.map(({name}) => name.text).join('_') || 'list')}_`;
      const lines = elements.map(({name: element, index}) => {
        const of = inside.t.k === 'vec' ? inside.t.of : inside.t.of[index];
        const name = local(element.text);
        const symbol = this.symbol(element);
        if (inside.t.k === 'vec' && this.isAsked(symbol, node)) {
          const found = this.found(value(list, inside.t, 'place'), {literal: index});
          ctx.bindings.set(symbol, {name, t: found.t, own: 'place', maybe: true, missing: this.isMissing(element)});
          return `let ${name} = ${found.code};`;
        }
        ctx.bindings.set(symbol, {name, t: of, own: t.copies(of) ? 'copy' : 'place'});
        // Without one, the test stops here.
        return `let ${name} = ${list}${inside.t.k === 'vec' ? `[${index}]` : `.${index}`}${t.copies(of) ? '' : '.clone()'};`;
      });
      return [`let ${list} = ${this.own(inside)};`, ...lines].join('\n');
    }
    for (const {name} of pattern.elements) if (!ts.isIdentifier(name)) throw new Review(node, 'an object taken apart in another way');
    const {account} = t;
    if (inside.t.k === account.k) inside.t = {k: 'struct', fields: ['username', 'password'].map((name) => ({name, t: t.str}))};
    if (inside.t.k !== 'struct') throw new Review(node, `taking apart ${inside.t.text ?? inside.t.k}`);
    const simple = /^[a-z_\d]+$/.test(inside.code);
    // What is left keeps the name that the suite gives it.
    const rest = pattern.elements.find((element) => element.dotDotDotToken);
    const from = simple ? inside.code : rest ? local(rest.name.text) : `${local(pattern.elements.map((element) => element.name.getText()).join('_'))}_`;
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
        if (this.typeAt(element.name).k === 'mobile') continue;
        if (this.isPhone(element.name)) {
          if (element.initializer) this.isGiven(element.initializer);
          continue;
        }
        throw new Review(element, `the field ${source}`);
      }
      const name = local(element.name.getText());
      let code = `${from}.${snake(source)}${t.copies(field.t) ? '' : '.clone()'}`;
      let of = field.t;
      // What is always there needs no default.
      if (element.initializer && of.k === 'opt') {
        this.hasNoNull(element.name);
        of = of.of;
        const instead = this.settled(this.expression(element.initializer, of));
        code = this.orDefault(code, instead, this.coerced(instead, of, element.initializer), element.initializer);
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
      if (!ts.isIdentifier(bare.left)) throw new Review(bare, 'a change inside an object');
      this.canChange(bare.left);
      const target = this.expression(bare.left);
      const more = this.settled(this.expression(bare.right));
      if (!['num', 'str'].includes(target.t.k) || more.t.k !== target.t.k) throw new Review(bare, `${more.t.text ?? more.t.k} added to ${target.t.text ?? target.t.k}`);
      const symbol = this.symbol(bare.left);
      const kept = this.ctx.bindings.get(symbol)?.t ?? this.item(symbol, bare).state?.t;
      if (kept?.k !== target.t.k) throw new Review(bare, 'a change to a value that may not be there');
      if (!this.ctx.bindings.has(symbol)) {
        // What a file keeps is read as a copy, so it's put back.
        const sum = target.t.k === 'num' ? `${target.code} + ${this.float(more)}` : `format!("{}{}", ${target.code}, ${more.code})`;
        return `${this.path(this.reference(symbol, bare))}.set(${sum});`;
      }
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

  /** Sends to review a change to a parameter, or to what a loop or a pattern gives: Rust has them without `mut`. */
  canChange(node) {
    const binding = this.ctx.bindings.get(this.symbol(node));
    if (binding && !binding.closed && !binding.mutable) throw new Review(node, 'a change to what a helper, a loop or a pattern gives');
  }

  assign(node) {
    const {ts, ctx} = this;
    if (!ts.isIdentifier(node.left)) throw new Review(node, 'a change inside an object');
    const symbol = this.symbol(node.left);
    const binding = ctx.bindings.get(symbol);
    if (binding) {
      if (binding.closed) throw new Review(node, CLOSED, {quiet: true});
      if (binding.t.k === 'mobile') {
        // It is the phone's before and after.
        this.areGiven(node.right);
        return '';
      }
      this.canChange(node.left);
      if (binding.changes && this.isAssigned(symbol, this.scopeOf(ts.declaration(symbol)), true) && !this.isFresh(node.right)) throw new Review(node, SHARED, {call: 'list.push'});
      const inside = this.settled(this.expression(node.right, binding.t));
      return `${binding.name} = ${this.alone(this.coerced(inside, binding.t, node.right))};`;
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

  /** `code` as a whole value, where Rust asks for no parentheses around it. */
  alone(code) {
    let depth = 0;
    const end = [...code].findIndex((one) => (one === '(' ? ++depth : one === ')' ? --depth : depth) === 0);
    return / as f64\)$/.test(code) && end === code.length - 1 ? code.slice(1, -1) : code;
  }

  own(inside) {
    if (inside.t.k === 'num') return this.float(inside);
    // An array written there, of texts that it borrows.
    if (inside.elements) return `${inside.code}${inside.elements === 'str' ? '.map(str::to_owned)' : ''}.to_vec()`;
    if (t.copies(inside.t) || inside.own === 'own') return inside.code;
    if (inside.own === 'ref' && inside.t.k === 'str') return `${this.atom(inside)}.to_owned()`;
    if (inside.own === 'ref' && inside.t.k === 'opt' && inside.t.of.k === 'str') return `${this.atom(inside)}.map(str::to_owned)`;
    if (inside.own === 'ref' && inside.t.k === 'opt' && inside.t.of.k === 'vec') return `${this.atom(inside)}.map(|list_| list_.to_vec())`;
    if (inside.own === 'ref' && inside.t.k === 'opt') return `${this.atom(inside)}.cloned()`;
    if (inside.own === 'ref' && inside.t.k === 'vec') return `${this.atom(inside)}.to_vec()`;
    return `${this.atom(inside)}.clone()`;
  }

  /** A number that counts things. */
  whole(inside) {
    if (inside.int) return inside.code;
    return Number.isInteger(inside.literal) && inside.literal >= 0 ? String(inside.literal) : `${this.use('position')}(${this.float(inside)})`;
  }

  /** Code for a closure that the translation writes, where nothing can wait. */
  still(code, node) {
    if (/\.await\b/.test(unquoted(code))) throw new Review(node, "waiting for a value where Rust can't");
    return code;
  }

  borrowed(inside) {
    if (inside.t.k === 'num') return this.float(inside);
    if (t.copies(inside.t) || inside.own === 'ref') return inside.code;
    if (inside.t.k === 'opt') return `${this.atom(inside)}${['str', 'vec'].includes(inside.t.of.k) ? '.as_deref()' : '.as_ref()'}`;
    return `&${this.atom(inside)}`;
  }

  /** `inside` as an owned value of the type `to`. */
  coerced(inside, to, node) {
    const from = inside.t;
    if (to.k === 'opt') {
      if (inside.nothing) return 'None';
      if (this.isOtherList(from, to)) throw new Review(node, 'a list of other things than the ones it goes to');
      if (from.k === 'opt') return this.own(inside);
      return `Some(${this.coerced(inside, to.of, node)})`;
    }
    if (from.k === 'opt') throw new Review(node, 'a value that may not be there');
    if (to.k === 'pattern' && ['str', 'regex'].includes(from.k)) return `TextPattern::from(${this.own(inside)})`;
    if (to.k === 'struct' && from.k === 'struct' && t.key(to) !== t.key(from)) return this.rebuilt(inside, to, node);
    if (to.k !== from.k) throw new Review(node, `${from.text ?? from.k} where ${to.text ?? to.k} goes`);
    if (this.isOtherList(from, to)) throw new Review(node, 'a list of other things than the ones it goes to');
    return this.own(inside);
  }

  /** Asks that `node` doesn't give a platform of its own to who takes it for the phone's. */
  keepsPlatform(node) {
    const {ts} = this;
    const {Any, Unknown} = ts.TypeFlags;
    const K = ts.SyntaxKind;
    const bare = this.bare(node);
    // Of two values TypeScript keeps only what they share, and the platform of one of them would go.
    const isChoice = ts.isBinaryExpression(bare) && [K.QuestionQuestionToken, K.BarBarToken].includes(bare.operatorToken.kind);
    const written = ts.isConditionalExpression(bare) ? [bare.whenTrue, bare.whenFalse] : isChoice ? [bare.left, bare.right] : ts.isArrayLiteralExpression(bare) ? [...bare.elements] : [];
    // Two lists are told apart by what they hold.
    const inside = (type) => {
      const there = this.checker.getNonNullableType(type);
      return this.checker.isArrayType(there) ? inside(this.checker.getTypeArguments(there)[0]) : there;
    };
    const takes = (one) => this.types.takesPlatform(inside(this.checker.getTypeAtLocation(one)));
    // When the type of the choice still says it, who copies it asks, unless TypeScript takes the first for one that is always there: `all[0] ?? other`.
    const isFirst = isChoice && this.checker.getNonNullableType(this.checker.getTypeAtLocation(bare.left)) === this.checker.getTypeAtLocation(bare.left);
    const isOther = isFirst && !takes(bare.right) && inside(this.checker.getTypeAtLocation(bare.right)).flags & ts.TypeFlags.Object;
    if (written.some(takes) && (isOther || !takes(bare))) throw new Review(node, 'an object that only sometimes has the platform of the phone');
    const isWritten = ts.isObjectLiteralExpression(bare) || ts.isArrayLiteralExpression(bare) || ts.isConditionalExpression(bare);
    // Each value written in these is asked by itself, by the type that it's written for.
    if (isWritten && (bare === node || !((this.checker.getContextualType(bare)?.flags ?? 0) & (Any | Unknown)))) return;
    // What `as` says of a value doesn't change it.
    const to = this.checker.getContextualType(node) ?? this.checker.getTypeAtLocation(node);
    if (this.types.leavesPlatform(this.checker.getTypeAtLocation(bare), to)) throw new Review(node, "another platform than the phone's", {call: 'platform'});
  }

  /** A struct with the fields that another one has. */
  rebuilt(inside, to, node) {
    const isKept = ({fields}) => fields.some(({name}) => name === 'platform');
    // A table of the file keeps the ones that are written there, whatever its type says.
    const takes = this.checker.getContextualType(node) ?? this.checker.getTypeAtLocation(node);
    if (isKept(inside.t) && !isKept(to) && this.types.hasFixture(this.checker.getNonNullableType(takes), {deep: true})) throw new Review(node, "another platform than the phone's", {call: 'platform'});
    const shared = to.fields.filter((field) => inside.t.fields.some((one) => one.name === field.name));
    if (shared.length > 1 && !/^[\w.]+$/.test(inside.code)) {
      // What gives it runs once, and not once for each field.
      return `{\nlet made_ = ${this.own(inside)};\n${this.rebuilt(value('made_', inside.t, 'place'), to, node)}\n}`;
    }
    const fields = to.fields.map((field) => {
      const from = inside.t.fields.find((one) => one.name === field.name);
      // The phone's isn't in the struct, but it's there.
      if (!from && field.name === 'platform' && this.types.hasFixture(this.checker.getNonNullableType(this.checker.getTypeAtLocation(this.bare(node))), {deep: true})) throw new Review(node, 'the platform of the phone where a value goes');
      if (!from) return `${snake(field.name)}: None`;
      return `${snake(field.name)}: ${this.coerced(value(`${inside.code}.${snake(field.name)}`, from.t, 'place'), field.t, node)}`;
    });
    return `${this.spell('owned', to, node).replace(/<.*/, '')} { ${fields.join(', ')} }`;
  }

  returned(inside, to, node) {
    if (to.k === 'num' && inside.int) return `${inside.code} as f64`;
    if (to.k === 'fn') return inside.code;
    // A written list is still an array, which `own` turns into what is given.
    const moved = inside.variable && !inside.elements && !this.ctx.frames.length && inside.own === 'place';
    if (moved && to.k === inside.t.k && t.key(to) === t.key(inside.t) && !this.ctx.closure) return inside.code;
    return this.coerced(inside, to, node);
  }

  /** Whether two lists, or two values that may not be there, hold structs that Rust tells apart. */
  isOtherList(from, to, isInside = false) {
    // A value goes to one that may not be there, or to data of any shape, but not the ones that a list holds.
    if (from.k !== to.k) return to.k === 'pattern' || (isInside && from.k !== 'void');
    if (['vec', 'opt'].includes(to.k)) return [from.of, to.of].every(({k}) => k === 'struct') ? t.key(to.of) !== t.key(from.of) : this.isOtherList(from.of, to.of, true);
    return to.k === 'tuple' && (to.of.length !== from.of.length || to.of.some((one, index) => t.key(one) !== t.key(from.of[index])));
  }

  /** `inside` as an argument for a parameter of the type `to`. */
  argument(inside, to, node) {
    const from = inside.t;
    if (to.k === 'pattern') return this.text(inside, node);
    if (to.k === 'opt') {
      if (inside.nothing) return 'None';
      if (this.isOtherList(from, to)) throw new Review(node, 'a list of other things than the ones it goes to');
      if (from.k === 'opt') return this.borrowed(inside);
      return `Some(${this.argument(inside, to.of, node)})`;
    }
    if (from.k === 'opt') throw new Review(node, 'a value that may not be there');
    if (to.k === 'struct' && t.key(to) !== t.key(from)) return `&${this.rebuilt(inside, to, node)}`;
    if (to.k !== from.k) throw new Review(node, `${from.text ?? from.k} where ${to.text ?? to.k} goes`);
    if (this.isOtherList(from, to)) throw new Review(node, 'a list of other things than the ones it goes to');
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
      if (!inside.loose && inside.code?.endsWith('.is_some()')) return {code: inside.code.replace(/some\(\)$/, 'none()'), negated: inside};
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
      case 'num': return inside.int ? {code: `${inside.code} != 0`, loose: true} : {code: this.isSome(this.float(inside)), loose: true};
      case 'opt':
        if (inside.t.of.k === 'str') return {code: `${this.borrowed(inside)}.is_some_and(|text| !text.is_empty())`};
        if (inside.t.of.k === 'bool') return {code: `${this.atom(inside)} == Some(true)`, loose: true};
        if (inside.t.of.k === 'num') return {code: `${this.atom(inside)}.is_some_and(|number| ${this.isSome('number')})`};
        return {code: `${this.atom(inside)}.is_some()`};
      // It fails when there's none, so it's always there.
      case 'loc': case 'frame': case 'struct': case 'vec': case 'day': return {fixed: true, why: 'the value is always there'};
      default: throw new Review(node, `a condition on ${inside.t.text ?? inside.t.k}`);
    }
  }

  /** Whether `node` is the platform of the phone, one of the fixtures of a test. */
  isPhone(node) {
    const {ts} = this;
    const bare = this.bare(node);
    // What `as` says of a value doesn't change it, and `!` only says that it's there.
    const typeOf = (object) => {
      const type = this.checker.getTypeAtLocation(this.bare(object));
      return ts.isNonNullExpression(object) ? this.checker.getNonNullableType(type) : type;
    };
    const isField = (object, name) => name === 'platform' && !this.acts(object) && this.types.hasPlatform(typeOf(object)) && this.comesFromTest(object);
    if (ts.isPropertyAccessExpression(bare)) return isField(bare.expression, bare.name.text);
    if (!ts.isIdentifier(bare)) return false;
    const symbol = this.symbol(bare);
    if (!symbol || this.ctx.bindings.has(symbol)) return false;
    const from = ts.declaration(symbol);
    if (from && ts.isBindingElement(from)) return isField(from.parent, (from.propertyName ?? from.name).getText());
    // The one that `signature` leaves out.
    return !!from && ts.isParameterDeclaration(from) && bare.text === 'platform' && from.parent === this.ctx.item.function;
  }

  /** Sends to review a platform that isn't the phone's: the helper that takes it asks the phone. */
  isGiven(node) {
    if (!this.isPhone(node)) throw new Review(node, "another platform than the phone's", {call: 'platform'});
  }

  /**
   * The same, for the fixtures in an object, or in each of the two a `?:` chooses from. The fields of
   * the object that aren't in `kept` go with the fixtures, so they can't do anything.
   */
  areGiven(node, kept = []) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    const bare = this.bare(node);
    if (ts.isObjectLiteralExpression(bare)) {
      for (const property of bare.properties) {
        if (ts.isSpreadAssignment(property)) this.areGiven(property.expression, kept);
        else if (this.nameOf(property) === 'platform') this.isGiven(property.initializer ?? property.name);
        else if (!kept.includes(this.nameOf(property))) {
          const given = property.initializer ?? (ts.isShorthandPropertyAssignment(property) ? property.name : undefined);
          // A function, written there or named, would never be called.
          if (!given || this.checker.getTypeAtLocation(given).getCallSignatures().length) throw new Review(property, 'a fixture that is written there');
          if (this.types.hasFixture(this.checker.getNonNullableType(this.checker.getTypeAtLocation(given)), {deep: true})) this.areGiven(given);
          else this.isStill(given);
        }
      }
    } else if (ts.isConditionalExpression(bare)) {
      this.isStill(bare.condition);
      this.areGiven(bare.whenTrue, kept);
      this.areGiven(bare.whenFalse, kept);
    } else if (ts.isBinaryExpression(bare) && [K.QuestionQuestionToken, K.BarBarToken, K.AmpersandAmpersandToken].includes(bare.operatorToken.kind)) {
      this.areGiven(bare.left, kept);
      this.areGiven(bare.right, kept);
    } else {
      this.isStill(bare);
      // Only what has a fixture has to be the test's: any other value that goes beside them is like the rest.
      const type = this.checker.getNonNullableType(this.checker.getTypeAtLocation(bare));
      if (this.types.hasFixture(type, {deep: true})) this.isOfTest(bare);
      // The fixtures were checked where they were put together, and any other platform is a value like the rest.
      if (this.checker.getPropertiesOfType(type).some(({name}) => name === 'platform') && !this.types.hasPlatform(type)) this.isGiven(bare);
    }
  }

  /** Sends to review what does something to give the fixtures: they don't pass to Rust, and it would go with them. */
  isStill(node) {
    if (this.acts(node)) throw new Review(node, 'the fixtures that a call gives');
  }

  /** Sends to review a device, a screen or an app that isn't known to come from the test, which has the phone's. */
  isOfTest(node) {
    if (!this.comesFromTest(node)) throw new Review(node, 'a fixture that is written there');
  }

  comesFromTest(node) {
    const {ts} = this;
    const bare = this.bare(node);
    if (ts.isPropertyAccessExpression(bare)) return this.comesFromTest(bare.expression);
    if (bare.kind === ts.SyntaxKind.NullKeyword || bare.text === 'undefined') return true;
    const isPattern = ts.isObjectBindingPattern(bare);
    if (!ts.isIdentifier(bare) && !isPattern) return false;
    let from = isPattern ? bare : this.symbol(bare) && ts.declaration(this.symbol(bare));
    while (from && (ts.isBindingElement(from) || ts.isObjectBindingPattern(from) || ts.isArrayBindingPattern(from))) from = from.parent;
    // A test, or a helper, takes them; what a variable of theirs holds was checked where it was declared.
    return !!from && (ts.isParameterDeclaration(from) || this.ctx.declared.has(from));
  }

  /** Whether `node` does something, out of the functions it writes, and isn't only read. A call does if `does` says so. */
  acts(node, does = () => true) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    if (ts.isFunctionLike(node)) return false;
    if (ts.isCallExpression(node) && does(node)) return true;
    if ([K.NewExpression, K.AwaitExpression, K.DeleteExpression, K.YieldExpression, K.TaggedTemplateExpression, K.PostfixUnaryExpression].includes(node.kind)) return true;
    if (ts.isPrefixUnaryExpression(node) && [K.PlusPlusToken, K.MinusMinusToken].includes(node.operator)) return true;
    if (ts.isBinaryExpression(node) && node.operatorToken.kind >= K.FirstAssignment && node.operatorToken.kind <= K.LastAssignment) return true;
    return !!ts.forEachChild(node, (one) => this.acts(one, does) || undefined);
  }

  /** Whether `node` may change what another value reads. What JavaScript's own methods give, out of the ones that change a list, doesn't. */
  changes(node) {
    return this.acts(node, ({expression, arguments: given}) => {
      const callee = this.bare(expression);
      const name = this.ts.isPropertyAccessExpression(callee) ? callee.name : callee;
      const symbol = this.symbol(name);
      if (!symbol || !this.types.external(symbol) || CHANGES.has(name.text)) return true;
      // It runs the functions that it is given.
      return given.some((one) => {
        const callback = this.bare(one);
        return this.ts.isFunctionLike(callback) ? this.changes(callback.body) : this.checker.getTypeAtLocation(one).getCallSignatures().length > 0;
      });
    });
  }

  /** Whether `node` reads a variable that isn't a constant, also in a function that it writes. */
  reads(node) {
    const {ts} = this;
    const from = ts.isIdentifier(node) && this.symbol(node) && ts.declaration(this.symbol(node));
    // A constant may be a list, or a Map, that something fills.
    const fills = () => this.kindAt(node) === 'vec' ? this.isAssigned(this.symbol(node), this.scopeOf(from)) : this.checker.getTypeAtLocation(node).getSymbol()?.name === 'Map';
    return from ? ts.isVariableDeclaration(from) && (!(from.parent.flags & ts.NodeFlags.Const) || fills()) : !!ts.forEachChild(node, (one) => this.reads(one) || undefined);
  }

  /** Whether the values of `fields` would be others if they were worked out in the order of `names`. */
  isMoved(fields, names) {
    const seen = [...fields].filter(([name]) => names.includes(name)).map(([name, {node}]) => ({place: names.indexOf(name), changes: this.changes(node), reads: this.reads(node)}));
    return seen.some((one, index) => seen.slice(index + 1).some((later) =>
      later.place < one.place && ((one.changes && (later.changes || later.reads)) || (one.reads && later.changes))));
  }

  /** The name of a field written in an object. */
  nameOf({name}) {
    const {ts} = this;
    if (!ts.isComputedPropertyName(name)) return name.text;
    const inside = this.bare(name.expression);
    if (!ts.isStringLiteralLike(inside)) throw new Review(name, 'a field with a name worked out');
    return inside.text;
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
    if (this.isPhone(left)) {
      if (!PLATFORMS.includes(right.text)) return {fixed: !equal, why: `runs only on ${right.text}`};
      const only = PLATFORMS.filter((one) => (one === right.text) === equal);
      return {code: `crate::platform() ${equal ? '==' : '!='} ${platformOf(right.text)}`, loose: true, only};
    }
    if (left.getText().startsWith('process.env.')) return {fixed: !equal, why: `runs only with ${name} set`};
    return undefined;
  }

  /** Rust has one nothing: a null that `!` or `as` says is another thing would be there a value left out. */
  keepsNull(node, inside) {
    // TypeScript says that the text of an element may be null, and Rust fails when there's none.
    if (!['opt', 'json'].includes(inside.t.k)) return;
    const {Null, Undefined} = this.ts.TypeFlags;
    const [is, said, goes] = [this.checker.getTypeAtLocation(this.bare(node)), this.checker.getTypeAtLocation(node), this.checker.getContextualType(node)].map((type) => (type ? this.kindsOf(type) : 0));
    if (is & Null && !(said & Null) && (said | goes) & Undefined) throw new Review(node, 'a null where a value may be left out');
  }

  /** The kinds of value of a type, those of each part of a union together. */
  kindsOf(type) {
    return type.flags & this.ts.TypeFlags.Union ? type.getTypes().reduce((flags, one) => flags | one.flags, 0) : type.flags;
  }

  expression(node, expected) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    this.keepsPlatform(node);
    if (ts.isParenthesizedExpression(node)) {
      const inside = this.expression(node.expression, expected);
      return inside.loose ? {...inside, code: `(${inside.code})`, loose: false} : inside;
    }
    if (ts.isAsExpression(node) || ts.isNonNullExpression(node) || ts.isSatisfiesExpression(node)) {
      const inside = this.expression(node.expression, expected);
      this.keepsNull(node, inside);
      return inside;
    }
    if (ts.isAwaitExpression(node)) return this.settled(this.expression(node.expression, expected));
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return value(string(node.text), t.str, 'ref', {constant: true, literal: node.text});
    if (ts.isNumericLiteral(node)) return value(number(Number(node.text)), t.num, 'copy', {constant: true, literal: Number(node.text)});
    if (node.kind === K.TrueKeyword || node.kind === K.FalseKeyword) return value(node.getText(), t.bool, 'copy');
    if (node.kind === K.NullKeyword || node.getText() === 'undefined') return value('None', expected?.k === 'opt' ? expected : t.opt(t.str), 'own', {nothing: true});
    if (ts.isRegularExpressionLiteral(node)) return this.regularExpression(node);
    if (ts.isTemplateExpression(node)) return this.template(node);
    if (ts.isIdentifier(node)) return this.kept(node, this.identifier(node));
    if (ts.isPropertyAccessExpression(node)) return this.kept(node, this.property(node));
    if (ts.isElementAccessExpression(node)) return this.kept(node, this.element(node));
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
      const inside = value(binding.name, binding.t, binding.own, {int: binding.int, elements: binding.elements, changes: binding.changes, variable: true, closure: binding.closure, missing: binding.missing, mutates: binding.mutates});
      if (binding.maybe && this.asks(node)) return inside;
      return this.narrowed(inside, node);
    }
    if (!symbol) throw new Review(node, `the name ${node.text}`);
    const type = this.typeAt(node);
    if (type.k === 'mobile') {
      this.isOfTest(node);
      return value(this.mobile(), t.mobile, 'ref');
    }
    if (type.k === 'str' && this.isPhone(node)) return value('crate::platform().name()', t.str, 'ref');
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
    if (type.k === 'mobile') {
      this.isStill(node);
      this.isOfTest(node);
      return value(this.mobile(), t.mobile, 'ref');
    }
    const from = this.settled(this.expression(node.expression));
    const optional = !!node.questionDotToken;
    if (name === 'length') {
      if (from.t.k === 'str') return value(`${this.atom(from)}.encode_utf16().count()`, t.num, 'copy', {int: true});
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
    if (from.t.k === 'json') return value(`${this.atom(from)}[${string(name)}]`, t.json, 'place', {found: `${this.atom(from)}.get(${string(name)})`});
    if (from.t.k === 'opt' && from.t.of.k === 'struct' && optional) {
      const field = from.t.of.fields.find((one) => one.name === name);
      if (field?.t.k === 'json') {
        // Nothing of nothing is null, as a field that is not there.
        return value(`${this.borrowed(from)}.map_or(${this.use('Value')}::Null, |value| value.${snake(name)}.clone())`, t.json);
      }
      if (field) {
        const inner = value(`value.${snake(name)}`, field.t, t.copies(field.t) ? 'copy' : 'place');
        return value(`${this.borrowed(from)}.${field.t.k === 'opt' ? 'and_then' : 'map'}(|value| ${this.own(inner)})`, t.opt(field.t), 'own', {missing: this.isMissing(node)});
      }
    }
    if (from.t.k === 'struct' && !optional) {
      const field = from.t.fields.find((one) => one.name === name);
      if (field) return this.narrowed(value(`${this.atom(from)}.${snake(name)}`, field.t, t.copies(field.t) ? 'copy' : 'place'), node);
    }
    throw new Review(node, `.${name} of ${from.t.text ?? from.t.k}`);
  }

  /** A value of a list, by a position where there may be none. */
  found(from, position, of = from.t.of) {
    const known = position.int || (Number.isInteger(position.literal) && position.literal >= 0);
    const index = known && this.whole(position);
    const at = !known ? `${this.use('at')}(${this.borrowed(from)}, ${this.float(position)})` : `${this.atom(from)}.${index === '0' ? 'first()' : `get(${index})`}`;
    const read = `${at}${from.elements === 'str' ? '.copied().map(str::to_owned)' : '.cloned()'}`;
    return of.k === 'opt' ? value(`${read}.flatten()`, of) : value(read, t.opt(of));
  }

  element(node, maybe = this.asks(node) || !!node.questionDotToken) {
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
    if (at.literal < 0) throw new Review(node, 'a position before the first');
    if (maybe) return {...this.found(from, at), missing: this.isMissing(node)};
    return value(`${this.atom(from)}[${this.whole(at)}]`, from.t.of, from.elements === 'str' ? 'ref' : t.copies(from.t.of) ? 'copy' : 'place');
  }

  array(node, wanted) {
    // The list goes to one that may not be there.
    const expected = wanted?.k === 'opt' ? wanted.of : wanted;
    const own = expected?.k === 'vec' || expected?.k === 'tuple' ? expected : this.typeAt(node, this.title());
    const of = own.k === 'vec' && (expected || own.of.k === 'struct') ? own.of : undefined;
    const entries = node.elements.map((element) => this.settled(this.expression(element, of)));
    if (expected?.k === 'tuple') {
      // The last ones can be left out.
      if (entries.length > expected.of.length || expected.of.slice(entries.length).some(({k}) => k !== 'opt')) throw new Review(node, 'a tuple with other values than its type');
      const each = expected.of.map((to, index) => {
        const code = index < entries.length ? this.coerced(entries[index], to, node.elements[index]) : 'None';
        return code === 'None' ? `None::<${this.spell('owned', to.of, node)}>` : code;
      });
      return value(`(${each.join(', ')}${each.length === 1 ? ',' : ''})`, expected);
    }
    if (!entries.length) return value('Vec::new()', expected?.k === 'vec' ? expected : this.typeAt(node), 'own', {empty: true});
    const [first] = entries;
    if (entries.some((entry) => t.key(entry.t) !== t.key(first.t))) throw new Review(node, 'a list of different things');
    const texts = first.t.k === 'str' && entries.every((entry) => entry.own === 'ref');
    const code = `[${entries.map((entry) => (texts ? entry.code : this.own(entry))).join(', ')}]`;
    const constant = entries.every((entry) => entry.constant);
    return value(code, t.vec(first.t), 'own', {elements: texts ? 'str' : 'own', length: entries.length, constant});
  }

  object(node, expected) {
    const type = expected?.k === 'struct' ? expected : expected?.k === 'opt' && expected.of.k === 'struct' ? expected.of : this.typeAt(node, this.title());
    const kept = type.fields?.map(({name}) => name);
    if (type.k === 'mobile' || this.types.hasFixture(this.checker.getTypeAtLocation(node), {kept, deep: true})) this.areGiven(node, kept);
    if (type.k === 'mobile') return value(this.mobile(), t.mobile, 'ref');
    if (type.k !== 'struct') throw new Review(node, `an object of type ${type.text ?? type.k}`);
    const once = [];
    const given = this.options(node, once);
    for (const [name, one] of given) if (!type.fields.some((field) => field.name === name) && !one.once && this.acts(one.node)) throw new Review(one.node, 'a value that nothing takes');
    if (given.has('platform') && !given.get('platform').isPhone && this.types.takesPlatform(this.checker.getContextualType(node) ?? this.checker.getTypeAtLocation(node))) this.isGiven(given.get('platform').node);
    // Rust gives them their values in the order they are written, as JavaScript does.
    const written = [...given.keys()];
    const inOrder = type.fields.filter(({name}) => given.has(name)).sort((a, b) => written.indexOf(a.name) - written.indexOf(b.name));
    const fields = [...inOrder, ...type.fields.filter(({name}) => !given.has(name))].map((field) => {
      const one = given.get(field.name);
      if (!one && field.t.k !== 'opt') throw new Review(node, `an object without its ${field.name}`);
      return `${snake(field.name)}: ${one ? this.coerced(one.inside(field.t), field.t, one.node) : 'None'}`;
    });
    const code = `${this.spell('owned', type, node).replace(/<.*/, '')} { ${fields.join(', ')} }`;
    return value(once.length ? `{\n${once.join('\n')}\n${code}\n}` : code, type);
  }

  /**
   * The fields of an object, spelled out here or held in a variable. What a call gives has its fields
   * read one by one: the statement that names it, so that it runs once, is added to `once`.
   */
  options(node, once) {
    const {ts} = this;
    const fields = new Map();
    const put = (name, field) => {
      const before = fields.get(name);
      if (before && !before.once && this.acts(before.node)) throw new Review(before.node, 'a value that another one replaces');
      // Rust doesn't tell one that isn't given, which leaves the one before, from one given as undefined.
      if (before && field.maybe) throw new Review(before.node, 'a default for an option that may not be given');
      // It takes the place of the last one, which is when it runs.
      fields.delete(name);
      fields.set(name, field);
    };
    if (!node || node.getText() === 'undefined') return fields;
    const bare = this.bare(node);
    if (!ts.isObjectLiteralExpression(bare)) {
      let from = this.settled(this.expression(bare));
      // The phone's isn't in the struct, but it's there.
      const type = this.checker.getTypeAtLocation(bare);
      const isPhone = this.types.takesPlatform(type) && !from.t.fields?.some(({name}) => name === 'platform');
      if (isPhone && !this.types.takesPlatform(type, {always: true})) throw new Review(node, 'an object that only sometimes has the platform of the phone');
      if (isPhone) fields.set('platform', {node, isPhone, inside: () => value('crate::platform().name()', t.str, 'ref')});
      if (from.t.k === 'mobile') return fields;
      if (from.t.k !== 'struct') throw new Review(node, `options of type ${from.t.text ?? from.t.k}`);
      const acts = this.acts(bare);
      if (acts && once) {
        const name = `made${once.length ? once.length + 1 : ''}_`;
        once.push(`let ${name} = ${this.own(from)};`);
        from = value(name, from.t, 'place');
      } else if (acts && from.t.fields.length > 1) throw new Review(node, 'an object that a call gives, taken apart');
      for (const field of from.t.fields)
        fields.set(field.name, {node, once: acts && !!once, maybe: field.t.k === 'opt', inside: () => value(`${from.code}.${snake(field.name)}`, field.t, t.copies(field.t) ? 'copy' : 'place')});
      return fields;
    }
    for (const property of bare.properties) {
      if (ts.isSpreadAssignment(property)) {
        const made = once?.length;
        const spread = this.options(property.expression, once);
        // It runs before the object is written, and so before the values that go first in it.
        const first = once?.length > made && [...fields.values()].find((one) => !one.once && (this.changes(one.node) || this.reads(one.node)));
        if (first) throw new Review(first.node, 'a value made before what a call gives');
        for (const [name, field] of spread) put(name, field);
      }
      else if (ts.isShorthandPropertyAssignment(property)) put(property.name.text, {node: property.name, inside: () => this.identifier(property.name)});
      else if (ts.isPropertyAssignment(property)) put(this.nameOf(property), {node: property.initializer, inside: (of) => this.settled(this.expression(property.initializer, of))});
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
        return value(`${this.use('json_or')}(${this.borrowed(left)}, ${code})`, t.json, 'own', {there: true});
      }
      // It fails when there's none, so there's always one.
      if (left.t.k !== 'opt') return left;
      const right = this.settled(this.expression(node.right, left.t.of));
      if (right.t.k === 'opt') return value(`${this.own(left)}.or_else(|| ${this.still(this.own(right), node)})`, left.t);
      if (right.literal === '') return value(`${this.own(left)}.unwrap_or_default()`, left.t.of);
      if (right.constant && right.t.k === 'num') return value(`${this.own(left)}.unwrap_or(${this.float(right)})`, left.t.of);
      return value(`${this.own(left)}.unwrap_or_else(|| ${this.still(this.coerced(right, left.t.of, node.right), node)})`, left.t.of);
    }
    if (kind === K.BarBarToken || kind === K.AmpersandAmpersandToken) {
      const type = this.typeAt(node.left);
      if (kind === K.BarBarToken && type.k === 'str') {
        const left = this.settled(this.expression(node.left));
        const right = this.settled(this.expression(node.right));
        if (right.t.k !== 'str') throw new Review(node, 'one thing or another of a different kind');
        if (left.t.k === 'opt') return value(`match ${this.own(left)} { Some(text_) if !text_.is_empty() => text_, _ => ${this.own(right)} }`, t.str, 'own', {loose: true});
        return value(`match ${this.own(left)} { text_ if text_.is_empty() => ${this.own(right)}, text_ => text_ }`, t.str, 'own', {loose: true});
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
    if (operator === '+' && (left.t.k === 'str' || right.t.k === 'str')) {
      const other = [left, right].find(({t: {k}}) => !['str', 'num', 'failure', 'bool'].includes(k));
      if (other) throw new Review(node, `${other.t.text ?? other.t.k} inside a text`);
      return value(`format!("{}{}", ${left.code}, ${right.code})`, t.str);
    }
    if (operator === '==' || operator === '!=') {
      const isStrict = kind === K.EqualsEqualsEqualsToken || kind === K.ExclamationEqualsEqualsToken;
      if (isStrict && [left, right].some((side) => side.t.k === 'opt')) this.hasOneNothing(node, ...[[node.left, left], [node.right, right]].map(([side, {t, missing}]) => [this.checker.getTypeAtLocation(side), t, missing]));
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

  closure(node, {isLent = false} = {}) {
    const {ctx, ts} = this;
    if (!ts.isArrowFunction(node) && !ts.isFunctionExpression(node)) throw new Review(node, 'a function given by its name');
    const signature = this.checker.getSignatureFromDeclaration(node);
    const type = this.types.function(signature, this.title());
    this.keepsPlatform(node);
    const params = node.parameters.map((parameter, index) => {
      const of = type.params[index];
      if (parameter.initializer && this.types.hasFixture(this.checker.getTypeAtLocation(parameter))) this.areGiven(parameter.initializer);
      if (!ts.isIdentifier(parameter.name)) {
        if (of.k === 'mobile') return undefined;
        throw new Review(parameter, 'a function inside another that takes its parameter apart');
      }
      if (of.k === 'mobile') return undefined;
      const name = local(parameter.name.text);
      ctx.bindings.set(this.symbol(parameter.name), {name, t: of, own: isLent ? this.lent(of) : t.copies(of) ? 'copy' : 'ref'});
      if (['pattern', 'fn'].includes((of.k === 'opt' ? of.of : of).k)) throw new Review(parameter, 'a function inside another that takes a text or a pattern');
      return `${name}: ${this.spell('parameter', of, parameter)}`;
    });
    const before = ctx.closure;
    ctx.closure = true;
    const body = this.body(node, type.ret);
    ctx.closure = before;
    let mutates = false;
    const holds = new Map();
    for (const symbol of ctx.bindings.keys()) {
      const declared = symbol && ts.declaration(symbol);
      const isOutside = declared && (declared.pos < node.pos || declared.end > node.end);
      // To call one that changes something is to change it.
      if (isOutside && (this.isAssigned(symbol, node) || (ctx.bindings.get(symbol).mutates && this.names(symbol, node)))) mutates = true;
      if (isOutside && this.names(symbol, node)) holds.set(symbol, this.isAssigned(symbol, node) || !!ctx.bindings.get(symbol).mutates);
    }
    const escapes = ts.isReturnStatement(node.parent) || (ts.isArrowFunction(node.parent) && node.parent.body === node);
    return value(`${type.async ? 'async ' : ''}${escapes ? 'move ' : ''}|${params.filter(Boolean).join(', ')}| {\n${body}\n}`, type, 'own', {mutates, holds, literalClosure: true});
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
    if (text === 'Number.parseInt') {
      const [given, base] = node.arguments;
      const radix = base ? this.expression(base).literal : 0;
      if (!Number.isInteger(radix) || (base && (radix < 2 || radix > 36))) throw new Review(node, 'parseInt with another base', {call: 'Number.parseInt'});
      return value(`${this.use('parse_int')}(${this.borrowed(this.settled(this.expression(given)))}, ${radix})`, t.num, 'copy');
    }
    const type = this.checker.getTypeAtLocation(callee.expression);
    const symbol = type.getNonNullableType().getSymbol();
    const receiver = this.typeAt(callee.expression);
    if (receiver.k === 'mobile') {
      this.areGiven(callee.expression);
      return this.fixture(node, callee, symbol?.name ?? '', name);
    }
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
    if (this.closes(name, node)) {
      this.drop(node, 'there is no session of the API to close');
      return value('', t.none);
    }
    const method = this.method(node, callee, on);
    const args = method.params.map((parameter, index) => {
      const given = node.arguments[index];
      // A null that travels says that nothing was given, unless the method can't go without the argument.
      const type = given && this.checker.getTypeAtLocation(given);
      if (given && this.types.mayBeNull(parameter.canLack ? type : this.checker.getNonNullableType(type), parameter.t)) throw new Review(given, 'a null given to the data', {call: name});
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
    const from = this.ts.declaration(symbol);
    const known = this.methods.get(id);
    if (known?.from === from) {
      // Each item notes the structs it names.
      for (const one of [...known.params.map((parameter) => parameter.t), known.ret]) if (one.k !== 'void') this.spell('owned', one, node);
      return known;
    }
    const [signature] = this.checker.getTypeAtLocation(callee).getCallSignatures();
    const title = pascal(source);
    const type = this.types.ofData(signature, title);
    const params = signature.getParameters().map((parameter, index) => {
      const declaration = this.ts.declaration(parameter);
      const of = type.params[index];
      const given = this.checker.getTypeOfSymbol(parameter);
      const canLack = !!(declaration.initializer || declaration.questionToken || this.kindsOf(given) & this.ts.TypeFlags.Undefined);
      return {name: local(parameter.name), t: canLack ? t.opt(of) : of, canLack};
    });
    const call = on ? `${this.types.source(symbol)}().${source}` : source;
    // The project answers by the name alone.
    if ([...this.methods.values()].some((one) => one.source === source)) throw new Review(node, `two functions of the data called ${source}`, {call});
    const data = (of) => ['str', 'num', 'bool', 'void', 'json'].includes(of.k) || (['opt', 'vec'].includes(of.k) && data(of.of)) || (of.k === 'struct' && of.fields.every((field) => data(field.t)));
    const gives = this.types.awaited(signature.getReturnType());
    const isFixture = this.types.hasFixture(this.checker.getNonNullableType(gives), {deep: true});
    if (isFixture || ![...params.map((parameter) => parameter.t), type.ret].every(data)) throw new Review(node, `${call} gives or takes more than data`, {call});
    const mark = (of, how) => {
      if (of.k === 'struct') {
        of[how] = true;
        of.fields.forEach((field) => mark(field.t, how));
      } else if (of.of) mark(of.of, how);
    };
    mark(type.ret, 'read');
    params.forEach((parameter) => mark(parameter.t, 'written'));
    const method = {
      on: on?.name, source, from, name: unique(snake(source), on ? this.scope(`${on.name}::`, ['open', 'clone', 'fmt']) : this.scope('data', ['data']), '_'), params, ret: type.ret, at: this.at(from),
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
        if (of.k === 'mobile') {
          if (given) this.areGiven(given);
          return undefined;
        }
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
        if (inside.t.k === 'json') {
          // A field that is not there and one that is null are different numbers.
          const found = inside.there ? `Some(${this.borrowed(inside)})` : inside.found;
          if (!found) throw new Review(node, 'the number of a value that may not be there', {call: 'Number'});
          return value(`${this.use('json_number')}(${found})`, t.num, 'copy');
        }
        if (inside.t.k === 'str') return value(`${this.use('number')}(${this.borrowed(inside)})`, t.num, 'copy');
      }
      throw new Review(node, callee.text, {call: callee.text});
    }
    if (!symbol) throw new Review(node, callee.text, {call: callee.text});
    if (callee.text === 'usesMetro') return value('false', t.bool, 'copy');
    if (this.types.data.includes(callee.text)) {
      const type = this.typeAt(node);
      if (type.k === 'data') {
        // The project answers for one client, and doesn't know which one asks.
        if (node.arguments.length) throw new Review(node, `${callee.text} with arguments`, {call: callee.text});
        return value(`${type.name}::open()`, type);
      }
      return this.dataMethod(node, callee, undefined);
    }
    const item = this.reference(symbol, node);
    if (!item.function) throw new Review(node, `a call to ${callee.text}`, {quiet: item.errors.length > 0});
    if (item.errors.some((error) => error.outside)) throw new Review(node, `what ${callee.text} gives`, {quiet: true});
    const signature = this.signature(item);
    const args = signature.mobile ? [this.mobile()] : [];
    // The arguments made there, or copied, which borrow nothing of what they read, and whether they share no list with it.
    const free = new Map();
    const isMade = (inside) => t.copies(inside.t) || (inside.own === 'own' && inside.t.k !== 'fn' && !inside.elements);
    const isApart = (inside, written) => t.still(inside.t) || (inside.t.k === 'vec' && t.still(inside.t.of) && this.makesList(written));
    signature.params.forEach((parameter, index) => {
      const given = node.arguments[index];
      if (given && parameter.platform) this.isGiven(given);
      else if (given && parameter.mobile) this.areGiven(given, parameter.fields?.map(({name}) => name));
      if (parameter.drop) return;
      if (parameter.fields) {
        const fields = given ? this.options(given) : new Map();
        const taken = parameter.fields.map(({name}) => name);
        for (const [name, one] of fields) if (!taken.includes(name) && this.acts(one.node)) throw new Review(one.node, 'a value that nothing takes');
        // Rust gives them in the order of the parameters.
        if (this.isMoved(fields, taken)) throw new Review(given, 'values made in another order than the helper takes them');
        const values = parameter.fields.map((field) => [field, fields.get(field.name)]).map(([field, one]) => [field, one, one?.inside(field.t)]);
        for (const [field, one, inside] of values) args.push(one ? this.argument(inside, field.t, one.node) : 'None');
        const written = values.filter(([, one]) => one);
        if (given && written.every(([, , inside]) => isMade(inside))) free.set(given, written.every(([, one, inside]) => isApart(inside, one.node)));
      } else if (parameter.t.k === 'fn') args.push(this.functionArgument(given, parameter));
      else if (!given) args.push('None');
      else {
        const inside = this.settled(this.expression(given, parameter.t.k === 'opt' ? parameter.t.of : parameter.t));
        if (isMade(inside)) free.set(given, isApart(inside, given));
        args.push(this.argument(inside, parameter.t, given));
      }
    });
    // The same, for the functions written in the call.
    const literals = node.arguments.map((one) => this.bare(one)).filter((one) => this.ts.isArrowFunction(one) || this.ts.isFunctionExpression(one));
    for (const one of literals) for (const [held, {t: of, mutates}] of this.ctx.bindings) {
      if (!held || of?.k === 'mobile' || (this.ts.declaration(held)?.pos >= one.pos && this.ts.declaration(held)?.end <= one.end) || !(this.isAssigned(held, one) || (mutates && this.names(held, one)))) continue;
      const names = (other) => this.names(held, other) || (this.ts.isIdentifier(this.bare(other)) && this.ctx.bindings.get(this.symbol(this.bare(other)))?.holds?.has(held));
      // Nothing read by a number or a boolean borrows it.
      const isCopied = (other) => t.copies(of) && this.names(held, other) && !this.ts.isFunctionLike(this.bare(other));
      if (node.arguments.some((other) => this.bare(other) !== one && names(other) && !(other.end <= one.pos && (isCopied(other) || (free.has(other) && (free.get(other) || t.still(of))))))) throw new Review(one, 'a variable that a function still holds');
    }
    const changing = args.filter((arg) => arg.startsWith('&mut '));
    if (new Set(changing).size < changing.length) throw new Review(node, 'a function that changes a variable given twice at once');
    let code = `${this.path(item)}(${args.join(', ')})`;
    // A future that holds itself has no size.
    if (signature.async && this.stack.includes(item)) code = `Box::pin(${code})`;
    return value(code, signature.ret, 'own', {async: signature.async});
  }

  /** Whether a list is another one, made by the call that gives it. */
  makesList(node) {
    const call = this.bare(node);
    return this.ts.isCallExpression(call) && this.ts.isPropertyAccessExpression(call.expression) && ['slice', 'map', 'filter', 'split'].includes(call.expression.name.text);
  }

  functionArgument(written, parameter) {
    const given = written ?? (parameter.initializer && this.bare(parameter.initializer));
    if (given) {
      const inside = this.expression(given, parameter.t);
      if (inside.t.k !== 'fn') throw new Review(given, 'a function made somewhere else');
      if (inside.t.async !== parameter.t.async) throw new Review(given, 'a function that waits where one that does not goes');
      // Rust turns neither what it takes nor what it gives into what the other one says.
      const {params, ret} = parameter.t;
      const gives = inside.t.ret;
      const isEmpty = ret.k === 'vec' && gives.k === 'vec' && gives.of.k === 'void';
      const isOther = inside.t.params.length > params.length || inside.t.params.some((one, index) => t.key(one) !== t.key(params[index])) || (t.key(ret) !== t.key(gives) && !isEmpty);
      if (isOther) throw new Review(given, 'a function that takes or gives other things');
      // A helper has in Rust the phone, and each field of what it takes apart.
      const named = inside.item?.function && this.signature(inside.item);
      if (named && (named.mobile || named.params.some(({drop, fields}) => drop || fields))) throw new Review(given, 'a function of the suite given by its name');
      if (inside.mutates && (parameter.t.async || ret.k !== 'void')) throw new Review(given, 'a function that changes a variable where Rust lets none');
      const unused = params.length - inside.t.params.length;
      if (unused && !inside.literalClosure) throw new Review(given, 'a function that takes fewer things, given by its name');
      if (unused) return inside.code.replace(/\|([^|]*)\|/, (_, taken) => `|${[taken, ...Array(unused).fill('_')].filter(Boolean).join(', ')}|`);
      const isShared = parameter.t.async || ret.k !== 'void' || (inside.closure && !inside.mutates);
      return inside.variable ? `${isShared ? '&' : '&mut '}${inside.code}` : inside.code;
    }
    const ignored = parameter.t.params.map(() => '_').join(', ');
    if (parameter.t.ret.k !== 'void') throw new Review(parameter.node, 'a function that may not be there');
    return `${parameter.t.async ? 'async ' : ''}|${ignored}| {}`;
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
    if (inside.t.k === 'json' && inside.there) return value(`${this.use('json_text')}(${this.borrowed(inside)})`, t.str);
    if (!['num', 'bool', 'failure'].includes(inside.t.k)) throw new Review(node, `String(${inside.t.text ?? inside.t.k})`);
    return value(`${this.atom(inside)}.to_string()`, t.str);
  }

  math(node, name) {
    const args = node.arguments.map((argument) => this.expression(argument));
    const numbers = args.map((inside) => this.float(inside));
    const lists = {min: 'least', max: 'greatest'};
    if (lists[name]) return value(`${this.use(lists[name])}(&[${numbers.join(', ')}])`, t.num, 'copy');
    if (!['abs', 'floor', 'ceil'].includes(name) || numbers.length !== 1) throw new Review(node, `Math.${name}`, {call: `Math.${name}`});
    // Written so, Rust knows the type of a number that says none.
    return value(`f64::${name}(${numbers[0]})`, t.num, 'copy');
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
      if (statements.length === 1 && ts.isThrowStatement(statements[0])) return value(`${tried}.unwrap_or_else(|_| ${this.still(this.throw(statements[0].expression), node)})`, step.t);
      throw new Review(node, 'a catch that does more', {call: 'Promise.catch'});
    }
    const instead = this.expression(handler.body, step.t);
    if (instead.nothing && step.t.k !== 'opt') return value(`${tried}.ok()`, t.opt(step.t));
    if (instead.async) throw new Review(node, 'a catch that waits', {call: 'Promise.catch'});
    return value(`${tried}.unwrap_or_else(|_| ${this.still(this.coerced(instead, step.t, handler.body), node)})`, step.t);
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
        this.optionsOf(args[1], [], name);
        const [x, y] = this.point(args[0]);
        return wait(`${this.use('tap_at')}(${mobile}, ${x}, ${y})`);
      }
      case 'swipe': {
        const fields = this.optionsOf(args[0], ['direction', 'from', 'to', 'momentum'], name);
        if (fields.has('momentum')) this.drop(node, 'momentum: a swipe of the whole screen is always the same');
        if (fields.has('from')) {
          const [from, to] = ['from', 'to'].map((end) => `(${this.point(fields.get(end).node).join(', ')})`);
          return wait(`${this.use('swipe')}(${mobile}, ${from}, ${to})`);
        }
        return wait(`${this.use('scroll')}(${mobile}, ${this.direction(fields)})`);
      }
      case 'scrollUntilVisible': {
        const target = this.expression(args[0]);
        const fields = this.optionsOf(args[1], ['direction', 'timeout', 'momentum'], name);
        if (fields.has('momentum')) this.drop(node, 'momentum: only the length of each step, and it ends at the element');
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
      this.optionsOf(second, ['visible'], name);
      return value(`${on}.${names[name]}(${this.text(this.expression(first), first)})`, more.t);
    }
    if (name === 'getByRole') {
      const role = this.expression(first).literal;
      if (!['button', 'link', 'textbox', 'switch'].includes(role)) throw new Review(node, `getByRole('${role}')`, {call: `getByRole('${role}')`});
      let code = `${on}.get_by_role(${string(role)})`;
      const isName = second && !this.ts.isObjectLiteralExpression(this.bare(second));
      const options = isName ? third : second;
      const fields = this.optionsOf(options, ['visible', 'name'], name);
      const named = isName ? this.expression(second) : fields.get('name')?.inside();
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

  /** The options of a call, which can't have others than the `known` ones. */
  optionsOf(node, known, name) {
    const fields = this.options(node);
    for (const option of fields.keys()) if (!known.includes(option)) throw new Review(node, `${name} with ${option}`, {call: `${name}({${option}})`});
    // These two don't pass to Rust.
    for (const [option, one] of fields) if (['visible', 'momentum'].includes(option) && this.acts(one.node)) throw new Review(one.node, 'a value that nothing takes');
    if (this.isMoved(fields, known)) throw new Review(node, 'values made in another order than they are used');
    return fields;
  }

  /** The two numbers of a point. */
  point(node) {
    const fields = this.optionsOf(node, ['x', 'y'], 'a point');
    return ['x', 'y'].map((axis) => this.float(fields.get(axis).inside(t.num)));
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

  /** The same, for a function that takes it borrowed. */
  reached(locator, fields) {
    return fields.has('timeout') ? `&${this.timed(locator, fields)}` : this.borrowed(locator);
  }

  onLocator(node, on, name) {
    const args = node.arguments;
    const found = this.finder(node, this.atom(on), name);
    if (found) return found;
    const wait = (code, type = t.none, more = {}) => value(code, type, 'own', {async: true, ...more});
    const act = (method, options, ...given) => {
      return wait(`${this.timed(on, this.optionsOf(options, ['timeout'], name))}.${method}(${given.join(', ')})`);
    };
    const reads = (code, type, more) => {
      if (args.length) throw new Review(node, `${name} with options`, {call: `${name}(options)`});
      return wait(code, type, more);
    };
    const written = () => this.borrowed(this.settled(this.expression(args[0])));
    switch (name) {
      case 'first': case 'last': return value(`${this.atom(on)}.${name}()`, t.loc);
      case 'nth': {
        const at = this.expression(args[0]);
        if (at.literal < 0) throw new Review(node, 'nth from the end', {call: 'Locator.nth(-1)'});
        return value(`${this.atom(on)}.nth(${this.whole(at)})`, t.loc);
      }
      case 'filter': {
        const fields = this.optionsOf(args[0], ['hasText'], name);
        const text = fields.get('hasText');
        const inside = text.inside();
        // A string is a part of the text here, and the whole of it elsewhere.
        const method = inside.t.k === 'regex' ? 'with_text' : 'containing';
        return value(`${this.atom(on)}.${method}(${this.text(inside, text.node)})`, t.loc);
      }
      case 'tap': case 'click': {
        const fields = this.optionsOf(args[0], ['timeout', 'position'], name);
        const position = fields.get('position');
        if (!position) return act('click', args[0]);
        const [x, y] = this.point(position.node);
        return wait(`${this.use('tap_inside')}(${this.mobile()}, ${this.reached(on, fields)}, ${x}, ${y})`);
      }
      case 'fill': return act('fill', args[1], written());
      case 'clear': return act('clear', args[0]);
      case 'pressSequentially': return act('type_text', args[1], this.typed(args[0]));
      case 'press':
        if (this.expression(args[0]).literal !== 'Enter') throw new Review(node, `press(${args[0].getText()})`, {call: `press(${args[0].getText()})`});
        this.optionsOf(args[1], [], name);
        return wait(`${this.mobile()}.press_enter()`);
      case 'swipe': {
        const fields = this.optionsOf(args[0], ['direction', 'momentum', 'timeout'], name);
        const momentum = fields.get('momentum');
        // The part of the element that the finger goes over.
        const share = {none: '0.5', slow: '0.25', fast: '0.8'}[momentum ? momentum.inside(t.str).literal : 'none'];
        if (!share) throw new Review(node, 'swipe with a momentum that is not written there', {call: 'swipe({momentum})'});
        return wait(`${this.use('scroll_inside')}(${this.mobile()}, ${this.reached(on, fields)}, ${this.direction(fields)}, ${share})`);
      }
      case 'textContent': case 'inputValue': return reads(`${this.atom(on)}.text()`, t.str);
      case 'allTextContents': return reads(`${this.use('texts')}(${this.borrowed(on)})`, t.vec(t.str));
      case 'isVisible': return reads(`${this.atom(on)}.is_visible()`, t.bool);
      case 'isHidden': return {...reads(`!${this.atom(on)}.is_visible().await`, t.bool), own: 'copy', async: false};
      case 'count': return reads(`${this.atom(on)}.count()`, t.num, {int: true});
      case 'boundingBox': return reads(`${this.atom(on)}.frame()`, t.frame);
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
    return this.onResult(node, inside, name, negated, message, this.checker.getTypeAtLocation(subject));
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
      return value(`${this.timed(on, this.optionsOf(options, ['timeout'], label))}.${method}(${given.join(', ')})`, t.none, 'own', {async: true});
    };
    if (plain[label]) return wait(args[0], plain[label]);
    if (texts[label]) return wait(args[1], texts[label], this.text(this.settled(this.expression(args[0])), args[0]));
    if (label === 'toHaveCount') {
      const count = this.expression(args[0]);
      return wait(args[1], 'assert_count', this.whole(count));
    }
    throw new Review(node, `expect(locator).${label}`, {call: `expect(locator).${label}`});
  }

  /** Whether a value of a list that may be empty is missing where TypeScript says that it's null, as in `all[0]?.note`. */
  isMissing(node) {
    const {Null, Undefined} = this.ts.TypeFlags;
    const type = this.checker.getTypeAtLocation(node);
    const flags = (type.getTypes?.() ?? [type]).map((part) => part.flags);
    return flags.some((flag) => flag & Null) && !flags.some((flag) => flag & Undefined);
  }

  /** A value that may be missing where TypeScript says null, only where it's compared, asked for or kept in a constant: anywhere else only its type is left. */
  kept(node, inside) {
    const {ts} = this;
    const K = ts.SyntaxKind;
    if (!inside.missing || this.asks(node)) return inside;
    let one = node;
    while (one.parent && this.bare(one.parent) === node) one = one.parent;
    const {parent} = one;
    const isCompared = ts.isBinaryExpression(parent) && [K.EqualsEqualsEqualsToken, K.ExclamationEqualsEqualsToken, K.EqualsEqualsToken, K.ExclamationEqualsToken].includes(parent.operatorToken.kind);
    const isConstant = ts.isVariableDeclaration(parent) && !!(parent.parent.flags & ts.NodeFlags.Const);
    const isExpected = ts.isCallExpression(parent) && /^expect\b/.test(parent.expression.getText());
    if (!isCompared && !isConstant && !isExpected) throw new Review(node, 'telling undefined from null');
    return inside;
  }

  /** Asks that a strict comparison doesn't tell `undefined` from `null`: Rust has one nothing. */
  hasOneNothing(node, ...sides) {
    const {Null, Undefined} = this.ts.TypeFlags;
    const [one, other] = sides.map(([type, of, missing]) => {
      const flags = (type.getTypes?.() ?? [type]).map((part) => part.flags);
      const isNull = flags.some((flag) => flag & Null);
      // What TypeScript takes for always there, as the first of a list, is undefined when it isn't.
      return {isNull, isMissing: missing || flags.some((flag) => flag & Undefined) || (of.k === 'opt' && !isNull)};
    });
    if ((one.isNull && other.isMissing) || (one.isMissing && other.isNull)) throw new Review(node, 'telling undefined from null');
  }

  /** The matchers of a value: a condition on `code`, which refers to it and is of `type` in the suite. */
  matcher(node, inside, name, args, from) {
    const {ts} = this;
    const there = this.checker.getNonNullableType(from);
    const fields = args[0] && ts.isObjectLiteralExpression(this.bare(args[0]));
    if (fields && inside.t.k === 'vec' && inside.t.of.k === 'struct' && ['toContain', 'toContainEqual'].includes(name))
      return {is: `${this.atom(inside)}.iter().any(|one_| ${this.still(this.fields(node, 'one_', inside.t.of, args[0], true, there.getNumberIndexType()), node)})`, show: inside.code};
    if (fields && ['toEqual', 'toMatchObject'].includes(name)) {
      const whole = name === 'toEqual';
      const isSubset = !whole || !!inside.isSubset;
      if (inside.t.k === 'struct') return {is: this.fields(node, inside.code, inside.t, args[0], whole, there, isSubset), show: inside.code};
      if (inside.t.k === 'opt' && inside.t.of.k === 'struct') {
        const same = this.still(this.fields(node, 'value_', inside.t.of, args[0], whole, there, isSubset), node);
        const among = (is) => `${this.borrowed(inside)}.is_some_and(|value_| ${is})`;
        // toMatchObject asks for an object, also when it's denied.
        return {is: among(same), ...(!whole && {denied: among(`!(${same})`)}), show: inside.code};
      }
    }
    const given = args[0] && this.settled(this.expression(args[0], inside.t));
    const type = inside.t.k;
    const {Null, Undefined} = ts.TypeFlags;
    if (type === 'opt' && name === 'toBeNull') this.hasOneNothing(node, [from, inside.t, inside.missing], [{flags: Null}, t.none]);
    if (type === 'opt' && name === 'toBeDefined') this.hasOneNothing(node, [from, inside.t, inside.missing], [{flags: Undefined}, t.none]);
    if (type === 'opt' && ['toBe', 'toEqual'].includes(name)) this.hasOneNothing(node, [from, inside.t, inside.missing], [this.checker.getTypeAtLocation(args[0]), given.t, given.missing]);
    // JavaScript takes two `NaN` for the same, and Rust doesn't. When they have to be equal that fails, and says both.
    const same = (one, other, equal) => {
      if (this.isCounted(undefined, inside) || this.isCounted(args[0], given)) return {is: equal.join(' == '), equal};
      return {is: `${this.use('same')}(${one}, ${other})`, equal, isRead: true};
    };
    switch (name) {
      case 'toBe': case 'toEqual': {
        if (type === 'num' && inside.int && given.int) return {is: `${inside.code} == ${given.code}`, equal: [inside.code, given.code]};
        if (type === 'num') return inside.int && Number.isInteger(given.literal) ? {is: `${inside.code} == ${given.literal}`, equal: [inside.code, String(given.literal)]} : same(`&[${this.float(inside)}]`, `&[${this.float(given)}]`, [this.float(inside), this.float(given)]);
        if (type === 'bool') return given.code === 'true' ? {is: inside.code} : given.code === 'false' ? {is: `!(${inside.code})`} : {is: `${this.atom(inside)} == ${this.atom(given)}`};
        if (type === 'str' && given.t.k === 'str') return given.literal === '' ? {is: `${this.atom(inside)}.is_empty()`} : {is: `${inside.deref ? '*' : ''}${this.atom(inside)} == ${this.atom(given)}`, equal: [inside.code, given.code]};
        if (type === 'opt' && given.nothing) return {is: `${this.atom(inside)}.is_none()`};
        if (type === 'opt' && (given.t.k === inside.t.of.k || given.t.k === 'opt') && ['str', 'num', 'bool'].includes(inside.t.of.k)) {
          const expected = given.t.k === 'opt' ? this.borrowed(given) : `Some(${this.borrowed(given)})`;
          if (inside.t.of.k === 'num') return same(`${this.atom(inside)}.as_slice()`, `${given.t.k === 'opt' ? this.atom(given) : expected}.as_slice()`, [this.borrowed(inside), expected]);
          return {is: `${this.borrowed(inside)} == ${expected}`, equal: [this.borrowed(inside), expected]};
        }
        if (type === 'json' && given.t.k === 'str') return {is: `${this.atom(inside)} == ${this.atom(given)}`, equal: [inside.code, given.code]};
        if (type === 'vec' && given.empty) return {is: `${this.atom(inside)}.is_empty()`};
        if (type === 'vec' && inside.t.of.k === 'opt' && given.t.k === 'vec') this.hasOneNothing(node, ...[[there, inside], [this.checker.getNonNullableType(this.checker.getTypeAtLocation(args[0])), given]].map(([list, one]) => [list.getNumberIndexType(), one.t.of]));
        if (type === 'vec' && given.t.k === 'vec' && !this.isOtherList(given.t, inside.t)) {
          // Whole, Rust compares only some kinds of list with others: a written one, a lent one, another of its own.
          const equal = [inside, given].map((list) => `${this.atom(list)}[..]`);
          return inside.t.of.k === 'num' ? same(this.borrowed(inside), this.borrowed(given), equal) : {is: equal.join(' == '), equal};
        }
        break;
      }
      case 'toHaveLength': if (type === 'vec') return {is: `${this.atom(inside)}.len() == ${this.whole(given)}`, equal: [`${this.atom(inside)}.len()`, this.whole(given)]}; break;
      case 'toMatch': if (type === 'str' && given.t.k === 'regex') return {is: `${given.code}.is_match(${this.borrowed(inside)})`}; break;
      case 'toContain':
        if (type === 'str' && given.t.k === 'str') return {is: `${this.atom(inside)}.contains(${this.borrowed(given)})`};
        if (type === 'vec' && inside.t.of.k === 'str' && given.t.k === 'str') return {is: `${this.iterate(inside)}.any(|one_| one_ == ${this.still(this.borrowed(given), node)})`};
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

  /** Whether the fields of `code` are the ones written in `node`, and there are no others if `whole`. In a subset, a field left out isn't one that holds `undefined`. */
  fields(node, code, of, written, whole, from, isSubset = false) {
    const {Null, Undefined} = this.ts.TypeFlags;
    const kinds = from.isUnionType() ? from.getTypes() : [from];
    // What the field is in each kind of a union: the ones that don't have it leave it missing.
    const propertiesOf = (name) => kinds.flatMap((kind) => this.checker.getPropertiesOfType(kind).filter((property) => property.name === name));
    const has = (type, flag) => (type.getTypes?.() ?? [type]).some((part) => part.flags & flag);
    const given = this.options(written);
    const missing = whole ? of.fields.find((field) => !given.has(field.name)) : undefined;
    if (missing) throw new Review(node, `an object without its ${missing.name}`);
    const all = [...given].map(([name, one]) => {
      const field = of.fields.find((known) => known.name === name);
      if (!field) throw new Review(one.node, `the field ${name}`);
      const properties = propertiesOf(name);
      const types = properties.map((property) => this.checker.getTypeOfSymbol(property));
      const isLeftOut = properties.length < kinds.length || properties.some((property) => property.flags & this.ts.SymbolFlags.Optional);
      if (isSubset && isLeftOut && has(this.checker.getTypeAtLocation(one.node), Undefined)) throw new Review(one.node, 'telling a field left out from one that is undefined');
      const inside = value(`${code}.${snake(name)}`, field.t, t.copies(field.t) ? 'copy' : 'place', {missing: types.length < kinds.length || types.some((type) => has(type, Undefined)), isSubset});
      // What all the kinds have, TypeScript joins, with what is inside.
      const joined = this.checker.getPropertiesOfType(from).find((property) => property.name === name);
      return this.matcher(node, inside, 'toEqual', [one.node], joined ? this.checker.getTypeOfSymbol(joined) : types.find((type) => has(type, Null)) ?? types[0]).is;
    });
    return all.join(' && ');
  }

  /** What JavaScript takes for true in a number: neither 0 nor `NaN`. */
  isSome(number) {
    return `f64::abs(${number}) > 0.0`;
  }

  /** Whether a number, or a list of them, is written there or counted, so that none is `NaN`. */
  isCounted(node, inside) {
    const {ts} = this;
    const bare = node && this.bare(node);
    return !!(inside.int || inside.constant) || (!!bare && ts.isArrayLiteralExpression(bare) && bare.elements.every((one) => ts.isNumericLiteral(one)));
  }

  optional(inside) {
    if (inside.t.of.k === 'str') return `${this.borrowed(inside)}.is_some_and(|text| !text.is_empty())`;
    if (inside.t.of.k === 'bool') return `${this.atom(inside)} == Some(true)`;
    if (inside.t.of.k === 'num') return `${this.atom(inside)}.is_some_and(|number| ${this.isSome('number')})`;
    return `${this.atom(inside)}.is_some()`;
  }

  onResult(node, inside, name, negated, message, from) {
    const structured = inside.t.k === 'struct' || (['opt', 'vec'].includes(inside.t.k) && inside.t.of.k === 'struct');
    const read = structured && /[(]/.test(inside.code);
    if (read) return value(`{\nlet value_ = ${this.own(inside)};\n${this.onResult(node, value('value_', inside.t, 'place', {missing: inside.missing}), name, negated, message, from).code};\n}`, t.none);
    const {is, denied = `!(${is})`, equal, isRead, show} = this.matcher(node, inside, name, node.arguments, from);
    let note = '';
    if (message) {
      const text = this.expression(message);
      note = text.format ? `, ${text.format}` : `, "{}", ${text.code}`;
    }
    if (equal && !(negated && isRead)) return value(`${negated ? 'assert_ne' : 'assert_eq'}!(${equal.join(', ')}${note})`, t.none);
    const shown = show ? [', "{}, it is {:?}", ', `, ${show}`] : [', "{}", ', ''];
    return value(`assert!(${negated ? denied : is}${note || `${shown[0]}${string(`expect(${node.expression.expression.getText().replace(/^expect\(|\)(\.not)?$/g, '')})${negated ? '.not' : ''}.${name}`)}${shown[1]}`})`, t.none);
  }

  poll(node, from, name, negated) {
    const [read, options] = from.arguments;
    const closure = this.closure(this.bare(read));
    const fields = this.optionsOf(options, ['timeout', 'interval', 'message'], 'expect.poll');
    const time = (name, otherwise) => {
      const given = fields.get(name)?.inside(t.num) ?? {literal: otherwise};
      return given.literal !== undefined ? this.time(duration(given.literal)) : `${this.use('ms')}(${this.float(given)})`;
    };
    const message = fields.get('message')?.inside(t.str).literal;
    if (fields.has('message') && message === undefined) throw new Review(node, 'expect.poll with a message made there', {call: 'expect.poll({message})'});
    const type = closure.t.ret;
    const subject = value(t.copies(type) ? '*value_' : 'value_', type, this.lent(type), {int: closure.int, deref: true, loose: type.k === 'opt' && t.copies(type)});
    const gives = this.types.awaited(this.checker.getSignatureFromDeclaration(this.bare(read)).getReturnType());
    const {is, denied = `!(${is})`} = this.matcher(node, subject, name, node.arguments, gives);
    const expected = `${negated ? 'not ' : ''}${name}(${node.arguments.map((argument) => argument.getText()).join(', ')})${message ? `, ${message},` : ''}`;
    const code = closure.t.async ? closure.code : `async ${closure.code}`;
    return value(`${this.use('poll')}(${time('timeout', 5000)}, ${time('interval', 100)}, ${string(expected)}, ${code}, |value_| ${this.still(negated ? denied : is, node)})`, t.none, 'own', {async: true});
  }

  // Texts, lists, dates and the rest of JavaScript.

  onValue(node, on, name, expected, optional) {
    const args = node.arguments;
    const code = this.atom(on);
    const given = (index, type) => {
      if (!args[index]) throw new Review(node, `.${name}() without its argument`);
      return this.settled(this.expression(args[index], type));
    };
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
        case 'startsWith':
        case 'endsWith':
        case 'includes':
          if (args.length > 1) throw new Review(node, `.${name}() from a position`, {call: `string.${name}`});
          return value(`${code}.${{startsWith: 'starts_with', endsWith: 'ends_with', includes: 'contains'}[name]}(${text(0)})`, t.bool, 'copy');
        case 'repeat': return value(`${code}.repeat(${this.float(given(0))} as usize)`, t.str);
        case 'split':
          if (given(0).literal === '') throw new Review(node, 'a text split in letters', {call: "string.split('')"});
          return value(`${code}.split(${text(0)}).map(str::to_owned).collect::<Vec<_>>()`, t.vec(t.str));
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
      if (digits !== undefined) return value(`${this.use('to_fixed')}(${this.float(on)}, ${digits})`, t.str);
      if (name === 'toString' && !args.length) return value(`${this.atom({...on, code: this.float(on)})}.to_string()`, t.str);
    }
    if (kind === 'day') {
      const parts = {getDate: 'date', getMonth: 'month', getFullYear: 'full_year'};
      if (parts[name]) return value(`${code}.${parts[name]}()`, t.num, 'copy');
    }
    if (kind === 'regex' && name === 'test') return value(`${code}.is_match(${text(0)})`, t.bool, 'copy');
    if (kind === 'map') {
      const [key] = [given(0)];
      if (name === 'get') return value(`${on.code}.with_borrow(|map_| map_.get(${this.still(this.borrowed(key), node).replace(/^&(\w+)$/, '$1.as_str()')}).cloned())`, t.opt(on.t.of));
      if (name === 'set') return value(`${on.code}.with_borrow_mut(|map_| map_.insert(${this.still(this.own(key), node)}, ${this.still(this.coerced(given(1), on.t.of, args[1]), node)}))`, t.none);
    }
    if (kind === 'vec') return this.onList(node, on, name, given);
    if (kind === 'opt' && optional) {
      // `value?.trim()`
      const inner = this.onValue(node, value('value_', on.t.of, 'place'), name, expected, false);
      return value(`${this.own(on)}.map(|value_| ${this.still(this.own(inner), node)})`, t.opt(inner.t));
    }
    throw new Review(node, `.${name}() of ${on.t.text ?? kind}`, {call: `${on.t.text ?? {str: 'string', vec: 'list', num: 'number', day: 'Date'}[kind] ?? kind}.${name}`});
  }

  /** How the code has a value that a list, or a poll, lends: of one that may not be there it's the whole option, and not what is inside. */
  lent(type) {
    return t.copies(type) ? 'copy' : type.k === 'opt' ? 'place' : 'ref';
  }

  /** The values of a list, borrowed. */
  iterate(on) {
    return `${this.atom(on)}.iter()${on.elements === 'str' ? '.copied()' : ''}`;
  }

  onList(node, on, name, given) {
    const list = this.atom(on);
    const iterate = this.iterate(on);
    const owned = on.elements === 'str' ? '.map(str::to_owned)' : '.cloned()';
    const callback = () => {
      const closure = this.closure(this.bare(node.arguments[0]), {isLent: true});
      if (closure.t.params.length > 1) throw new Review(node, `.${name}() with the position of each one`, {call: `list.${name}`});
      if (closure.t.async) throw new Review(node, `.${name}() with a function that waits`, {call: `list.${name}`});
      if (name !== 'map' && closure.t.ret.k !== 'bool') throw new Review(node, `.${name}() with a function that gives no true or false`, {call: `list.${name}`});
      const [, taken, body] = /^\|([^|]*)\| ([\s\S]*)$/.exec(closure.code);
      return {name: taken.split(':')[0] || '_', body, ret: closure.t.ret};
    };
    if (node.arguments.length > 1 && ['includes', 'indexOf'].includes(name)) throw new Review(node, `.${name}() from a position`, {call: `list.${name}`});
    if (on.t.of.k === 'opt' && ['join', 'includes', 'indexOf'].includes(name)) throw new Review(node, `.${name}() of a list where some may be missing`, {call: `list.${name}`});
    switch (name) {
      case 'push': {
        if (!on.changes) throw new Review(node, SHARED, {call: 'list.push'});
        if (!this.ts.isExpressionStatement(node.parent)) throw new Review(node, 'how many there are after adding one', {call: 'list.push'});
        this.changesAlone(node);
        return value([...node.arguments].map((_, index) => `${on.code}.push(${this.coerced(given(index, on.t.of), on.t.of, node)})`).join(';\n'), t.none);
      }
      case 'join': {
        if (!['str', 'num', 'bool'].includes(on.t.of.k)) throw new Review(node, `.join() of a list of ${on.t.of.text ?? on.t.of.k}`, {call: 'list.join'});
        const all = on.t.of.k === 'str' ? list : `${iterate}.map(ToString::to_string).collect::<Vec<_>>()`;
        return value(`${all}.join(${this.borrowed(given(0))})`, t.str);
      }
      case 'includes': return on.t.of.k === 'num' ? value(`${this.use('includes')}(${this.borrowed(on)}, ${this.float(given(0))})`, t.bool, 'copy')
        : on.t.of.k === 'bool' ? value(`${list}.contains(&${this.atom(given(0))})`, t.bool, 'copy')
        : value(`${iterate}.any(|one_| one_ == ${this.still(this.borrowed(given(0)), node)})`, t.bool, 'copy');
      case 'reverse':
        // It turns the list itself around, not only what it gives.
        if (on.changes) this.changesAlone(node);
        if (on.changes) return this.ts.isExpressionStatement(node.parent) ? value(`${on.code}.reverse()`, t.none) : value(`{\n${on.code}.reverse();\n${on.code}.clone()\n}`, on.t);
        if (!this.isFresh(this.bare(node.expression).expression)) throw new Review(node, SHARED, {call: 'list.reverse'});
        return value(`${iterate}.rev().map(ToOwned::to_owned).collect::<Vec<_>>()`, on.t);
      case 'indexOf': return value(`${iterate}.position(|one_| ${on.elements === 'str' ? '' : '*'}one_ == ${this.still(on.t.of.k === 'num' ? this.float(given(0)) : this.atom(given(0)), node)}).map_or(-1.0, |index| index as f64)`, t.num, 'copy');
      case 'slice': {
        if (!node.arguments.length || (node.arguments.length === 1 && given(0).literal === 0)) return value(on.elements ? this.own(on) : `${list}.to_vec()`, on.t);
        const [from, to] = [0, 1].map((index) => node.arguments[index] && given(index).literal);
        if (from === undefined || from < 0 || (node.arguments[1] && to === undefined)) {
          const position = (index) => `${this.atom({...given(index), code: this.float(given(index))})} as i64`;
          return value(`${this.use('part')}(${on.elements ? `&${this.own(on)}` : this.borrowed(on)}, ${position(0)}, ${node.arguments[1] ? `Some(${position(1)})` : 'None'})`, on.t);
        }
        const rest = to === undefined ? '' : to < 0 ? `.take(${list}.len().saturating_sub(${from - to}))` : `.take(${Math.max(0, to - from)})`;
        return value(`${iterate}${from ? `.skip(${from})` : ''}${rest}${owned}.collect::<Vec<_>>()`, on.t);
      }
      case 'every': case 'some': {
        const {name: one, body} = callback();
        return value(`${iterate}.${name === 'every' ? 'all' : 'any'}(|${t.copies(on.t.of) ? '&' : ''}${one}| ${body})`, t.bool, 'copy');
      }
      case 'filter': case 'find': {
        const {name: one, body} = callback();
        const end = name !== 'find' ? '.collect::<Vec<_>>()' : on.t.of.k === 'opt' ? '.flatten()' : '';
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
