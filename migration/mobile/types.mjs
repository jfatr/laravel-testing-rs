// What each TypeScript type becomes in Rust. `mobile` covers every fixture of a test: the app, its
// screen and the device are one `Mobile`.
import {RESERVED_TYPES, pascal, snake, unique} from './names.mjs';

const T = (k, more = {}) => ({k, ...more});
export const str = T('str');
export const num = T('num');
export const bool = T('bool');
export const none = T('void');
export const loc = T('loc');
export const regex = T('regex');
export const pattern = T('pattern');
export const mobile = T('mobile');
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

/** Whether nothing changes a value of this type from inside, as a list does: Rust's copy of it is the same as JavaScript's own. */
export const still = (t, within = []) =>
  t.k === 'str' || copies(t) ||
  (t.k === 'opt' && still(t.of, within)) ||
  (t.k === 'struct' && !within.includes(t.name) && t.fields.every((field) => still(field.t, [...within, t.name])));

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
    case 'tuple': return `(${t.of.map((of) => owned(of, lifetime)).join(', ')}${t.of.length === 1 ? ',' : ''})`;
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
      if (t.params.some((of) => (of.k === 'opt' ? of.of : of).k === 'pattern')) throw 'a function given that takes a text or a pattern';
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

/** Whether a value of the type `t` may have inside one of the type `one`. */
export const has = (t, one, within = []) =>
  key(t) === key(one) || (!within.includes(t) && [t.of, ...(t.fields ?? []).map((field) => field.t)].flat().some((part) => part?.k && has(part, one, [...within, t])));

const FIXTURES = new Set(['Screen', 'App', 'Device']);

/** Reads types through TypeScript's checker, naming each kind of object once. */
export class Types {
  constructor(ts, checker, data = []) {
    this.data = data;
    this.ts = ts;
    this.checker = checker;
    this.structs = new Map();
    this.clients = new Map();
    this.names = new Set(RESERVED_TYPES);
    this.within = new Set();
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
    // One that has itself inside has no size in Rust, and one that grows each time has no end.
    if (this.within.has(type.id) || this.within.size > 20) return {...unknown, text};
    this.within.add(type.id);
    try {
      return this.whole(type, name, text);
    } finally {
      this.within.delete(type.id);
    }
  }

  whole(type, name, text) {
    const {TypeFlags: F} = this.ts;
    const {checker} = this;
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
    if (checker.isTupleType(type)) {
      const parts = checker.getTypeArguments(type);
      // The ones of Rust have a value at least, and as many as they say.
      if (!parts.length || type.getTarget().fixedLength !== parts.length) return {...unknown, text};
      return T('tuple', {of: parts.map((part) => this.of(part, name))});
    }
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
    return this.named(T('struct', {name, fields}));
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
        if (this.isFixture(property, properties)) {
          fixtures++;
          continue;
        }
        const from = this.source(property);
        if (from) return T('data', {name: this.client(from)});
        return {...unknown, text, methods: true};
      }
      if (this.isPlatform(property, properties)) {
        // Who takes it may not be given one, and the phone always has it.
        if (this.isOptional(property)) return {...unknown, text};
        fixtures++;
        continue;
      }
      const t = of.flags & this.ts.TypeFlags.Unknown ? json : this.of(of, name + pascal(property.name));
      if (t.k === 'mobile') fixtures++;
      else fields.push({name: property.name, t});
    }
    if (fixtures === properties.length) return mobile;
    const isUnknown = ({k, of}) => k === 'unknown' || k === 'fn' || (['opt', 'vec'].includes(k) && isUnknown(of));
    if (fields.some((field) => isUnknown(field.t))) return {...unknown, text};
    // Two that Rust would call the same.
    if (new Set(fields.map((field) => snake(field.name))).size < fields.length) return {...unknown, text};
    const own = type.getSymbol()?.name;
    const alias = derived ? undefined : type.getAliasSymbol()?.name ?? (own?.startsWith('__') ? undefined : own);
    // Fixtures beside other values: the values stay in the object, the fixtures don't.
    const struct = T('struct', {name: pascal(alias ?? name), fields});
    return this.named(struct);
  }

  /**
   * Whether a field is the platform of the phone: the one of the packages, one beside other fixtures,
   * or the only one that a helper takes. Any other `platform` is a value like the rest.
   */
  isPlatform(property, beside) {
    const {ts} = this;
    if (property.name !== 'platform' || this.plain) return false;
    if (this.external(property)) return true;
    const isFixture = (one) => {
      const symbol = one !== property && this.checker.getTypeOfSymbol(one).getSymbol();
      return one.name === 'openLink' || (symbol && FIXTURES.has(symbol.name) && this.external(symbol));
    };
    if (beside.some(isFixture)) return true;
    // `Pick<Fixtures, 'platform'>` keeps where the field is written.
    const written = ts.declaration(property)?.parent;
    if (!written || !ts.isTypeLiteralNode(written)) return false;
    if (this.checker.getPropertiesOfType(this.checker.getTypeAtLocation(written)).some(isFixture)) return true;
    let parent = written.parent;
    while (ts.isIntersectionTypeNode(parent) || ts.isParenthesizedTypeNode(parent)) ({parent} = parent);
    return written.members.length === 1 && ts.isParameterDeclaration(parent);
  }

  /** Whether `object` leaves a field out of the struct: it's a fixture, or the part of the device a helper needs. */
  isFixture(property, beside) {
    const of = this.checker.getTypeOfSymbol(property);
    if (property.flags & this.ts.SymbolFlags.Method || of.getCallSignatures().length) return property.name === 'openLink';
    return this.isPlatform(property, beside) || this.of(of).k === 'mobile';
  }

  /** Whether a value is a fixture, or an object with one in it. The fields in `kept` aren't looked at, and `deep` looks inside the others. */
  hasFixture(type, {kept = [], deep = false} = {}) {
    // Asking names no struct.
    const before = this.asks;
    this.asks = true;
    try {
      return this.holds(type, kept, deep, new Set());
    } finally {
      this.asks = before;
    }
  }

  holds(type, kept, deep, seen) {
    // One that has itself inside.
    if (seen.has(type.id)) return false;
    if (seen.size > 500) return true;
    seen.add(type.id);
    if (deep) {
      const there = this.checker.getNonNullableType(type);
      const isList = this.checker.isArrayType(there) || this.checker.isTupleType(there);
      const {Union, Object: Objects, Intersection} = this.ts.TypeFlags;
      // A union of texts has none, however many they are.
      if (there.flags & Union) return there.getTypes().some((one) => one.flags & (Objects | Intersection) && this.holds(one, [], deep, seen));
      const parts = isList ? this.checker.getTypeArguments(there) : there === type ? [] : [there];
      if (parts.length) return parts.some((one) => this.holds(one, [], deep, seen));
    }
    const {k} = this.of(type);
    if (k !== 'struct' && k !== 'unknown') return k === 'mobile';
    // `Readonly<Where>` is written in TypeScript's library, and what it has is the suite's.
    if (type.getSymbol()?.name !== '__type' && this.external(type.getSymbol())) return false;
    const beside = this.checker.getPropertiesOfType(type);
    return beside.some((one) => !kept.includes(one.name) &&
      (this.isFixture(one, beside) || (deep && this.holds(this.checker.getTypeOfSymbol(one), [], deep, seen))));
  }

  /** Whether a value may be null, or have one inside, in what goes to one of the type `to`. */
  mayBeNull(type, to, seen = new Set()) {
    const {Null, Object: Objects, Union, Intersection} = this.ts.TypeFlags;
    const goes = to.k === 'opt' ? to.of : to;
    const pair = `${type.id}/${key(goes)}`;
    if (seen.has(pair)) return false;
    seen.add(pair);
    if (type.flags & Null) return true;
    if (this.checker.isArrayType(type) || this.checker.isTupleType(type)) return this.checker.getTypeArguments(type).some((one) => this.mayBeNull(one, goes.k === 'vec' ? goes.of : goes, seen));
    if (type.flags & Union) return type.getTypes().some((one) => this.mayBeNull(one, goes, seen));
    if (!(type.flags & (Objects | Intersection))) return false;
    return this.checker.getPropertiesOfType(type).some((one) => {
      const field = goes.fields?.find(({name}) => name === one.name);
      // One that the method doesn't take stays here.
      return (field || !goes.fields) && this.mayBeNull(this.checker.getTypeOfSymbol(one), field?.t ?? goes, seen);
    });
  }

  hasPlatform(type) {
    const properties = this.checker.getPropertiesOfType(type);
    return properties.some((property) => this.isPlatform(property, properties) && !this.isOptional(property));
  }

  /** The same, for a value that may be one of several: what an async function gives goes to a promise or to what it holds. `always` asks it of each one. */
  takesPlatform(type, {always = false} = {}) {
    const there = this.checker.getNonNullableType(type);
    return there.flags & this.ts.TypeFlags.Union ? there.getTypes()[always ? 'every' : 'some']((one) => this.hasPlatform(one)) : this.hasPlatform(there);
  }

  /** Whether `to` leaves out as the phone's a platform that `from` has as a value of its own, there or in what they hold. */
  leavesPlatform(from, to, seen = new Set(), depth = 0) {
    const {checker} = this;
    const [has, takes] = [from, to].map((one) => checker.getNonNullableType(one));
    const pair = `${has.id}/${takes.id}`;
    if (has === takes || seen.has(pair)) return false;
    seen.add(pair);
    // A generic type that holds itself, each time with another type, has no end.
    if (depth > 20) return true;
    // What an async function gives goes to a promise or to what it holds.
    const isUnion = (type) => !!(type.flags & this.ts.TypeFlags.Union);
    if (isUnion(has) || isUnion(takes)) {
      const {Object: Objects, Intersection} = this.ts.TypeFlags;
      const [ones, others] = [has, takes].map((type) => (isUnion(type) ? type.getTypes() : [type]).filter(({flags}) => flags & (Objects | Intersection)));
      return ones.some((one) => others.some((other) => this.leavesPlatform(one, other, seen, depth + 1)));
    }
    const isLeft = (one, other) => !!one && !!other && this.leavesPlatform(one, other, seen, depth + 1);
    const isList = (type) => checker.isArrayType(type) || checker.isTupleType(type) || this.isPromise(type) || type.getSymbol()?.name === 'PromiseLike';
    if (isList(has) && isList(takes)) {
      const [of, into] = [has, takes].map((type) => checker.getTypeArguments(type));
      return of.some((one, index) => isLeft(one, into[index] ?? into[0]));
    }
    const [gives, asks] = [has, takes].map((type) => type.getCallSignatures()[0]);
    if (gives && asks) {
      // A function takes what its caller gives, and gives what the caller takes.
      const [mine, theirs] = [gives, asks].map((signature) => signature.getParameters().map((one) => checker.getTypeOfSymbol(one)));
      return mine.some((one, index) => isLeft(theirs[index], one)) || isLeft(gives.getReturnType(), asks.getReturnType());
    }
    // `Readonly<Where>` is written in TypeScript's library, and what it has is the suite's.
    if (takes.getSymbol()?.name !== '__type' && this.external(takes.getSymbol())) return false;
    const given = checker.getPropertiesOfType(has);
    if (this.hasPlatform(takes) && given.some(({name}) => name === 'platform') && !this.hasPlatform(has)) return true;
    return checker.getPropertiesOfType(takes).some((field) => {
      const one = given.find(({name}) => name === field.name);
      return !!one && isLeft(checker.getTypeOfSymbol(one), checker.getTypeOfSymbol(field));
    });
  }

  /** Whether a field can be left out: the suite says so, also of the ones that it takes from the packages. */
  isOptional(property) {
    return !!(property.flags & this.ts.SymbolFlags.Optional);
  }

  /** What a method of the API takes and gives, which has no fixtures. */
  ofData(signature, name) {
    this.plain = true;
    try {
      return this.function(signature, name);
    } finally {
      this.plain = false;
    }
  }

  /** The function that makes the object with this method, if it's one that gives the suite its data. */
  source(method) {
    let from = this.external(method) ? undefined : this.ts.declaration(method);
    while (from && !(this.ts.isFunctionDeclaration(from) && this.data.includes(from.name?.text))) from = from.parent;
    return from?.name.text;
  }

  /** The type of a client of the API, by the function that opens it. */
  client(from) {
    if (!this.clients.has(from)) this.clients.set(from, unique(pascal(from), this.names));
    return this.clients.get(from);
  }

  named(struct) {
    const known = this.structs.get(key(struct));
    if (known || this.asks) return known ?? struct;
    struct.name = unique(struct.name, this.names);
    this.structs.set(key(struct), struct);
    return struct;
  }
}
