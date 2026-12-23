// What each TypeScript type becomes in Rust. `mobile` covers every fixture of a test: the app, its
// screen and the device are one `Mobile`.
import {pascal} from './names.mjs';

const T = (k, more = {}) => ({k, ...more});
export const str = T('str');
export const num = T('num');
export const bool = T('bool');
export const none = T('void');
export const loc = T('loc');
export const regex = T('regex');
export const pattern = T('pattern');
export const mobile = T('mobile');
export const platform = T('platform');
export const frame = T('frame');
export const day = T('day');
export const failure = T('failure');
export const account = T('account');
/** Data whose fields TypeScript doesn't know. */
export const json = T('json');
export const unknown = T('unknown');
export const opt = (of) => (of.k === 'opt' || of.k === 'json' ? of : T('opt', {of}));
export const vec = (of) => T('vec', {of});

const COPY = new Set(['num', 'bool', 'day', 'frame', 'void']);
export const copies = (t) => COPY.has(t.k) || (t.k === 'opt' && copies(t.of));

/** Whether a value of this type borrows the test's `Mobile`. */
export const borrows = (t) =>
  t.k === 'loc' ||
  ((t.k === 'opt' || t.k === 'vec') && borrows(t.of)) ||
  (t.k === 'tuple' && t.of.some(borrows)) ||
  (t.k === 'struct' && t.fields.some((field) => borrows(field.t)));

/** Whether there's an empty value of this type. */
export const empties = (t) =>
  t.k === 'struct' ? t.fields.every((field) => empties(field.t)) : t.k === 'tuple' ? t.of.every(empties) : ['str', 'num', 'bool', 'opt', 'vec', 'void', 'json'].includes(t.k);

/** The type of a value that is owned: a variable, a field, what a function returns. */
export function owned(t, lifetime = "'_") {
  switch (t.k) {
    case 'str': return 'String';
    case 'num': return 'f64';
    case 'bool': return 'bool';
    case 'void': return '()';
    case 'loc': return `MobileLocator<${lifetime}>`;
    case 'regex': return 'Regex';
    case 'pattern': return 'TextPattern';
    case 'frame': return 'Frame';
    case 'day': return 'Day';
    case 'failure': return 'Failure';
    case 'account': return 'Credentials';
    case 'json': return 'Value';
    case 'opt': return `Option<${owned(t.of, lifetime)}>`;
    case 'vec': return `Vec<${owned(t.of, lifetime)}>`;
    case 'tuple': return `(${t.of.map((of) => owned(of, lifetime)).join(', ')})`;
    case 'struct': return t.name + (borrows(t) ? `<${lifetime}>` : '');
    case 'data': return t.name;
    default: throw `a value of type ${t.text ?? t.k}`;
  }
}

/** The type of a parameter, which borrows what isn't copied. */
export function parameter(t, lifetime = "'_") {
  switch (t.k) {
    case 'str': return '&str';
    case 'pattern': return 'impl Into<TextPattern>';
    case 'vec': return `&[${owned(t.of, lifetime)}]`;
    case 'opt': return copies(t.of) ? owned(t) : `Option<${parameter(t.of, lifetime)}>`;
    case 'fn': {
      const takes = t.params.map((of) => parameter(of, "'_")).join(', ');
      const gives = t.ret.k === 'void' ? '' : ` -> ${owned(t.ret)}`;
      return `impl ${t.async ? 'AsyncFn' : t.ret.k === 'void' ? 'FnMut' : 'Fn'}(${takes})${gives}`;
    }
    default: return copies(t) ? owned(t) : `&${owned(t, lifetime)}`;
  }
}

export const key = (t) =>
  t.k === 'struct'
    ? `{${t.fields.map((field) => `${field.name}:${key(field.t)}`).sort().join(',')}}`
    : t.k === 'tuple'
      ? `(${t.of.map(key).join()})`
      : t.of ? `${t.k}<${key(t.of)}>` : t.k;

const FIXTURES = new Set(['Screen', 'App', 'Device']);

/** Reads types through TypeScript's checker, naming each kind of object once. */
export class Types {
  constructor(ts, checker, data = []) {
    this.data = data;
    this.ts = ts;
    this.checker = checker;
    this.structs = new Map();
  }

  external(symbol) {
    return !!symbol?.declarations?.some(({path}) => path.includes('/node_modules/') || path.startsWith('bundled:'));
  }

  isPromise(type) {
    return type.getSymbol()?.name === 'Promise';
  }

  awaited(type) {
    return this.isPromise(type) ? this.checker.getTypeArguments(type)[0] : type;
  }

  /** Whether TypeScript knows this value is there, after the checks around it. */
  isThere(type) {
    const {Null, Undefined, Any, Unknown} = this.ts.TypeFlags;
    const parts = type.isUnionType() ? type.getTypes() : [type];
    return !parts.some((part) => part.flags & (Null | Undefined | Any | Unknown));
  }

  of(type, name = 'Values') {
    const {TypeFlags: F} = this.ts;
    const {checker} = this;
    const flags = type.flags;
    if (flags & F.StringLike) return str;
    if (flags & F.NumberLike) return num;
    if (flags & F.BooleanLike) return bool;
    if (flags & (F.Void | F.Undefined | F.Null | F.Never)) return none;
    const text = checker.typeToString(type);
    if (type.isUnionType()) {
      const all = type.getTypes();
      const there = all.filter((part) => !(part.flags & (F.Null | F.Undefined)));
      const parts = [...new Map(there.map((part) => this.of(part, name)).map((t) => [key(t), t])).values()];
      let t = parts[0];
      if (parts.length > 1) {
        const kinds = new Set(parts.map((part) => part.k));
        if (kinds.size === 2 && kinds.has('str') && kinds.has('regex')) t = pattern;
        else t = this.merged(parts, name) ?? {...unknown, text};
      }
      return there.length === all.length ? t : t ? opt(t) : none;
    }
    if (/^Record<string, unknown>$/.test(text)) return json;
    const symbol = type.getSymbol();
    if (symbol && this.external(symbol)) {
      if (symbol.name === 'Locator') return loc;
      if (FIXTURES.has(symbol.name)) return mobile;
      if (symbol.name === 'Secret') return str;
      if (symbol.name === 'RegExp') return regex;
      if (symbol.name === 'Date') return day;
      if (symbol.name === 'Credential') return account;
      if (symbol.name === 'Promise') return this.of(this.awaited(type), name);
    }
    if (checker.isTupleType(type))
      return T('tuple', {of: checker.getTypeArguments(type).map((part) => this.of(part, name))});
    if (checker.isArrayType(type)) return vec(this.of(checker.getTypeArguments(type)[0], name));
    const [signature] = type.getCallSignatures();
    if (signature) return this.function(signature, name);
    // `Pick<Fixtures, 'screen'>` and its kind are declared by TypeScript, with the suite's fields.
    const derived = ['Pick', 'Omit', 'Partial', 'Required', 'Readonly'].includes(type.getAliasSymbol()?.name);
    if (type.flags & F.Object && (derived || !this.external(symbol))) return this.object(type, name, text, derived);
    return {...unknown, text};
  }

  /** The objects of a list that don't all have the same fields: the ones some lack are optional. */
  merged(parts, name) {
    if (parts.some((part) => part.k !== 'struct')) return undefined;
    const names = [...new Set(parts.flatMap((part) => part.fields.map((field) => field.name)))];
    const fields = [];
    for (const field of names) {
      const given = parts.map((part) => part.fields.find((one) => one.name === field)?.t ?? none);
      const kinds = new Map(given.filter((t) => t.k !== 'void').map((t) => (t.k === 'opt' ? t.of : t)).map((t) => [key(t), t]));
      if (kinds.size !== 1) return undefined;
      const [t] = kinds.values();
      fields.push({name: field, t: given.some((one) => ['void', 'opt'].includes(one.k)) ? opt(t) : t});
    }
    return this.named(T('struct', {name, fields, fixtures: false}));
  }

  function(signature, name) {
    const ret = signature.getReturnType();
    return T('fn', {
      params: signature.getParameters().map((symbol) => this.of(this.checker.getTypeOfSymbol(symbol), name)),
      ret: this.of(this.awaited(ret), name),
      async: this.isPromise(ret)
    });
  }

  object(type, name, text, derived = false) {
    const properties = this.checker.getPropertiesOfType(type);
    if (!properties.length) return {...unknown, text};
    const fields = [];
    let fixtures = 0;
    for (const property of properties) {
      const of = this.checker.getTypeOfSymbol(property);
      if (property.flags & this.ts.SymbolFlags.Method || of.getCallSignatures().length) {
        // Only the part of the device a helper needs, spelled out.
        if (property.name === 'openLink') {
          fixtures++;
          continue;
        }
        const from = this.source(property);
        if (from) return T('data', {name: pascal(from)});
        return {...unknown, text, methods: true};
      }
      const t = property.name === 'platform' ? platform : of.flags & this.ts.TypeFlags.Unknown ? json : this.of(of, name + pascal(property.name));
      if (t.k === 'mobile' || t.k === 'platform') fixtures++;
      else fields.push({name: property.name, t});
    }
    if (fixtures === properties.length) return mobile;
    if (fields.some((field) => field.t.k === 'unknown' || field.t.k === 'fn')) return {...unknown, text};
    const own = type.getSymbol()?.name;
    const alias = derived ? undefined : type.getAliasSymbol()?.name ?? (own?.startsWith('__') ? undefined : own);
    // Fixtures beside other values: the values stay in the object, the fixtures don't.
    const struct = T('struct', {name: pascal(alias ?? name), fields, fixtures: fixtures > 0});
    return this.named(struct);
  }

  /** The function that makes the object with this method, if it's one that gives the suite its data. */
  source(method) {
    let from = this.external(method) ? undefined : this.ts.declaration(method);
    while (from && !(this.ts.isFunctionDeclaration(from) && this.data.includes(from.name?.text))) from = from.parent;
    return from?.name.text;
  }

  named(struct) {
    const known = this.structs.get(key(struct));
    if (known) return known;
    const taken = new Set([...this.structs.values()].map((other) => other.name));
    for (let i = 2, base = struct.name; taken.has(struct.name); i++) struct.name = `${base}${i}`;
    this.structs.set(key(struct), struct);
    return struct;
  }
}
