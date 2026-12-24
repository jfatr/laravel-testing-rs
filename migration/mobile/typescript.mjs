// Opens a suite with the JavaScript API of TypeScript 7.1, the one the suite itself installs.
import {existsSync, readFileSync} from 'node:fs';
import {createRequire} from 'node:module';
import {dirname, join} from 'node:path';
import {pathToFileURL} from 'node:url';

/** The TypeScript of `LARAVEL_TEST_TYPESCRIPT`, or the first one with an API from `root` upwards. */
export function find(root, given = process.env.LARAVEL_TEST_TYPESCRIPT) {
  const works = (path) => {
    const manifest = join(path, 'package.json');
    if (!existsSync(manifest)) return false;
    return !!JSON.parse(readFileSync(manifest, 'utf8')).exports?.['./sync'];
  };
  if (given) {
    if (works(given)) return given;
    throw new Error(`LARAVEL_TEST_TYPESCRIPT is not a TypeScript 7.1 or later: ${given}`);
  }
  for (let folder = root; ; folder = dirname(folder)) {
    const path = join(folder, 'node_modules/typescript');
    if (works(path)) return path;
    if (folder === dirname(folder)) break;
  }
  throw new Error(`No TypeScript 7.1 or later above ${root}: install the suite's packages or set LARAVEL_TEST_TYPESCRIPT`);
}

/** The syntax and the types of `files`, with what the compiler asks of both. */
export async function open(root, files, given) {
  const path = find(root, given);
  const require = createRequire(join(path, 'package.json'));
  const load = (name) => import(pathToFileURL(require.resolve(`typescript/${name}`)).href);
  const [{API, TypeFlags, SymbolFlags, ModuleKind, ModuleResolutionKind}, syntax] = await Promise.all([load('sync'), load('ast')]);
  const api = new API({cwd: root});
  const program = api.createProgram(files, {
    target: syntax.ScriptTarget.ES2023, module: ModuleKind.NodeNext, moduleResolution: ModuleResolutionKind.NodeNext, strict: true, skipLibCheck: true, noEmit: true,
    allowImportingTsExtensions: true, types: ['node']
  });
  const nodes = new Map();
  const project = program.getProject();
  const resolve = (handle) => {
    if (!nodes.has(handle)) nodes.set(handle, handle.resolve(project));
    return nodes.get(handle);
  };
  const ts = {
    ...syntax, TypeFlags, SymbolFlags,
    isStringLiteralLike: (node) => syntax.isStringLiteral(node) || syntax.isNoSubstitutionTemplateLiteral(node),
    isFunctionLike: (node) => syntax.isFunctionDeclaration(node) || syntax.isFunctionExpression(node) || syntax.isArrowFunction(node),
    forEachChild: (node, visit) => node.forEachChild(visit),
    /** Where a symbol is declared: the one with the body, when a function has several. */
    declaration: (symbol) => {
      const handle = symbol.valueDeclaration ?? symbol.declarations?.[0];
      const node = handle && resolve(handle);
      if (!node || !syntax.isFunctionDeclaration(node) || node.body) return node;
      return symbol.declarations.map(resolve).find((one) => syntax.isFunctionDeclaration(one) && one.body) ?? node;
    },
    version: JSON.parse(readFileSync(join(path, 'package.json'), 'utf8')).version
  };
  return {ts, program, checker: project.checker, close: () => api.close()};
}
