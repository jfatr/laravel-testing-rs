// Names and literals: from TypeScript's spelling to Rust's.
const KEYWORDS = new Set(
  ('as async await box break const continue crate do dyn else enum extern false final fn for gen if impl in let ' +
    'loop macro match mod move mut override priv pub ref return self static struct super trait true try type ' +
    'typeof unsafe unsized use virtual where while yield').split(' ')
);

const plain = (text) => text.normalize('NFD').replace(/\p{M}/gu, '');

export function snake(name) {
  const words = plain(name)
    .replace(/([a-z\d])([A-Z])/g, '$1_$2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1_$2')
    .replace(/[^A-Za-z\d]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .toLowerCase();
  const safe = /^\d/.test(words) || words === '' ? `_${words}` : words;
  return KEYWORDS.has(safe) ? `${safe}_` : safe;
}

/** What the runtime gives to generated code, and the names that code uses for itself. */
export const RUNTIME = [
  'at', 'attempt', 'capture', 'direction', 'dismiss_keyboard', 'given', 'greatest', 'includes', 'json_number', 'json_or', 'json_text', 'least', 'ms', 'now', 'now_iso', 'number', 'open_link', 'pad_start', 'parse_int', 'part', 'pause',
  'poll', 'position', 'regex', 'runs_on', 'same', 'scroll', 'scroll_inside', 'slice', 'swipe', 'tap_at', 'tap_inside', 'texts', 'to_fixed', 'within'
];
const TAKEN = new Set([...RUNTIME, 'app', 'credentials', 'data', 'failure', 'mobile', 'outcome', 'session']);

/** The types of the runtime that generated code names. */
export const TYPES = ['Credentials', 'Day', 'Direction', 'Failure', 'Flow', 'Frame', 'Mobile', 'MobileLocator', 'Platform', 'Regex', 'TextPattern', 'Value'];
/** What a type of the suite can't be called: those, and the others that generated code writes. */
export const RESERVED_TYPES = [
  ...TYPES, 'AsyncFn', 'Box', 'Clone', 'Data', 'Debug', 'Default', 'Duration', 'Err', 'Fn', 'FnMut', 'Into', 'None', 'Ok', 'Option', 'Result', 'S', 'Self',
  'Some', 'String', 'TestApp', 'Vec'
];
/** What a module of the suite can't be called: the others of the generated file, and the crates. */
export const RESERVED_MODULES = ['alloc', 'core', 'data', 'laravel', 'laravel_browser', 'laravel_testing', 'std', 'types'];

/** `base`, or with the next number when its scope has it already. It takes the name. */
export function unique(base, taken, join = '') {
  let name = base;
  for (let i = 2; taken.has(name); i++) name = `${base}${join}${i}`;
  taken.add(name);
  return name;
}

/** A comment, a raw text, which ends with the hashes it began with, and any other text. */
const TEXTS = /\/\/.*|\br(#*)"[\s\S]*?"\1|"(?:[^"\\]|\\[\s\S])*"/g;
/** The Rust in `code` without its comments and what its texts say, to look for something in it. */
export const unquoted = (code) => code.replace(TEXTS, (one) => (one.startsWith('/') ? '' : '""'));

/**
 * The name of a variable or a function, which can't hide what the code around it calls. It only ends
 * in `_` when it is one of `TAKEN` or a keyword: the names that the translation makes up end in it
 * too, as `one_`, so that a variable of the suite is never one of them.
 */
export function local(name) {
  const plain = snake(name);
  return TAKEN.has(plain) ? `${plain}_` : plain;
}

export const constant = (name) => snake(name).replace(/_$/, '').toUpperCase();

export const pascal = (name) =>
  snake(name)
    .split('_')
    .filter(Boolean)
    .map((word) => word[0].toUpperCase() + word.slice(1))
    .join('');

export function string(text) {
  const escaped = text.replace(/[\\"\n\r\t\0]|[\u0001-\u001f\u007f\u00a0\u202f\u200b-\u200f]/g, (character) => {
    const known = {'\\': '\\\\', '"': '\\"', '\n': '\\n', '\r': '\\r', '\t': '\\t', '\0': '\\0'};
    return known[character] ?? `\\u{${character.codePointAt(0).toString(16)}}`;
  });
  return `"${escaped}"`;
}

/** A raw string when the text has backslashes or quotes, as regular expressions do. */
export function raw(text) {
  if (!/[\\"]/.test(text) || /[\n\r\u00a0\u202f]/.test(text)) return string(text);
  let hashes = '';
  while (text.includes(`"${hashes}`)) hashes += '#';
  return `r${hashes}"${text}"${hashes}`;
}

export const number = (value) => (Number.isInteger(value) ? `${value}.0` : String(value));

export function duration(milliseconds) {
  return milliseconds % 1000 === 0
    ? `Duration::from_secs(${milliseconds / 1000})`
    : `Duration::from_millis(${milliseconds})`;
}

/**
 * The source of a JavaScript regular expression, for Rust's `regex` crate. Throws the reason when
 * the crate has nothing for it.
 */
export function regex(source, flags = '') {
  if (/\(\?(?:=|!|<=|<!)/.test(source)) throw 'a regular expression that looks ahead or behind';
  if (/\\[1-9]|\\k</.test(source)) throw 'a regular expression that refers back to a group';
  if (/[^gimsu]/.test(flags)) throw `a regular expression with the flag ${flags}`;
  let out = '';
  let inside = false;
  for (let i = 0; i < source.length; i++) {
    const character = source[i];
    if (character === '\\') {
      const next = source[++i];
      // Only the digits and letters of ASCII, as in JavaScript.
      if (next === 'd') out += inside ? '0-9' : '[0-9]';
      else if (next === 'w') out += inside ? '0-9A-Za-z_' : '[0-9A-Za-z_]';
      else if (next === '/') out += '/';
      else if (next === 'u') {
        const code = /^\{?([\da-fA-F]+)\}?/.exec(source.slice(i + 1).slice(0, source[i + 1] === '{' ? 10 : 4));
        if (!code) throw 'a regular expression with an unknown escape';
        out += `\\u{${code[1]}}`;
        i += code[0].length;
      } else out += `\\${next}`;
    } else if (inside && character === '[') out += '\\[';
    else if (inside && '&~-'.includes(character) && source[i + 1] === character) out += `\\${character}`;
    else {
      if (character === '[') inside = true;
      else if (character === ']') inside = false;
      out += character;
    }
  }
  const kept = flags.replace(/[gu]/g, '');
  return (kept ? `(?${kept})` : '') + out;
}

/** The replacement of a `replace`, where Rust writes its groups another way. */
export const replacement = (text) =>
  text.replace(/\$(\$|&|\d+)|\$/g, (_, group) =>
    group === '&' ? '${0}' : group && group !== '$' ? `\${${group}}` : '$$'
  );
