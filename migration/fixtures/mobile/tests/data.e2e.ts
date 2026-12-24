// What a test makes and reads without the app.
import {test} from '@e2e-dev/mobile';
import {expect, type Screen} from 'e2e';
import {cancelShipments, openApi, openStock} from './support/api.ts';
import {type Fixtures} from './support/steps.ts';

test('makes its data and reads what the app stored', async ({screen}) => {
  const api = await openApi();
  let articleId = '';
  const created: [string, string][] = [];
  try {
    articleId = await api.createArticle('Silla', 12.5);
    const {id, orderNumber} = await api.createOrder({articleId, paidBy: 'card'});
    created.push(['orders', id]);
    await screen.getByText(orderNumber).tap();
    await screen.getByText('Reembolsar').tap();

    expect(await api.storedOrder(id)).toEqual({status: 'refunded', lines: 1, note: null});
    const refund = await api.refundOf(id);
    expect(refund).toMatchObject({total: 12.5});
    await screen.getByText(refund?.number ?? '').tap();
    await expect.poll(() => api.hasOrdersIn(2026), {timeout: 20_000, interval: 1_000}).toBe(false);
  } finally {
    for (const [type, id] of created.reverse()) await api.remove(type, id).catch(() => {});
    if (articleId) await api.remove('articles', articleId);
    await api.close();
  }
});

test('reads fields of unknown type', async ({screen}) => {
  const api = await openApi();
  await screen.getByText('Borrar').tap();
  const names = (await api.findArticles('Silla', true))
    .filter((article) => Number(article.attributes?.price) === 12.5)
    .map((article) => String(article.attributes?.name ?? ''));
  expect(names).toEqual([]);
  const any = await api.hasOrdersIn(2026).finally(() => api.close());
  expect(any).toBe(true);
});

test('cancels what it sent', async ({screen}) => {
  try {
    await screen.getByText('Enviar').tap();
    expect(await cancelShipments()).toContain({status: 'sent', branch: 'new'});
  } finally {
    await cancelShipments();
  }
});

test('goes on after it removes something', async ({screen}) => {
  const api = await openApi();
  const id = await api.createArticle('Banco', 3);
  try {
    await screen.getByText('Banco').tap();
  } finally {
    await api.remove('articles', id);
  }
  await screen.getByText('Sin artículos').tap();
});

test('keeps what it reads and makes at the end', async ({screen}) => {
  const api = await openApi();
  let left = 0;
  try {
    await screen.getByText('Banco').tap();
  } finally {
    left = (await api.findArticles('Banco')).length;
    await api.remove('articles', '2');
  }
  expect(left).toBe(1);
  try {
    await screen.getByText('Mesa').tap();
  } finally {
    await api.createArticle('Mesa', 9);
  }
});

test('tells null from what is not there', async () => {
  const api = await openApi();
  const [first, , third] = await api.findArticles('Silla');
  expect(Number(first.attributes?.price)).toBe(12.5);
  expect(Number(third.attributes?.price ?? '0')).toBe(0);
  expect(third.attributes?.name ?? 'ninguno').toBe('ninguno');
});

test('takes the first of a search', async ({screen}) => {
  const api = await openApi();
  const [one] = await api.findArticles('Silla');
  if (!one) throw new Error('no chair');
  await screen.getByText(one.id).tap();
  const [maybe, other] = await api.findArticles('Mesa');
  expect(maybe).toBeDefined();
  expect(Number(maybe?.attributes?.price ?? '0')).toBe(0);
  await screen.getByText(other?.id ?? 'ninguna').tap();
  const all = await api.findArticles('');
  if (!all[0]) throw new Error('no articles');
  const third = all[2];
  if (third) await screen.getByText(third.id).tap();
});

test('checks what is left at the end', async ({screen}) => {
  const api = await openApi();
  try {
    await screen.getByText('Cerrar').tap();
  } finally {
    if (await api.hasOrdersIn(2026)) throw new Error('left over');
    await api.remove('articles', '3');
  }
});

test('keeps what a block tells the rest', async ({screen}) => {
  const api = await openApi();
  const failures: string[] = [];
  try {
    await screen.getByText('Cerrar').tap();
  } finally {
    failures.push('x');
    await api.close();
  }
  expect(failures).toHaveLength(1);
});

test('leaves from the cleanup', async ({screen}) => {
  let api: Awaited<ReturnType<typeof openApi>> | undefined;
  try {
    await screen.getByText('Cerrar').tap();
    api = await openApi();
  } finally {
    if (!api) return;
    await api.close();
  }
  await screen.getByText('Dos').tap();
});

test('does more than to clean, if there is something', async ({screen}) => {
  const api = await openApi();
  const other = (await screen.getByText('Aviso').isVisible()) ? screen.getByText('Cerrar') : undefined;
  try {
    await screen.getByText('Mesa').tap();
  } finally {
    await other?.tap();
    await api.close();
  }
  await screen.getByText('Dos').tap();
});

test('cleans with a function that it only names', async ({screen}) => {
  const api = await openApi();
  const restore = (name: string) => {
    left.push(name);
  };
  const left: string[] = [];
  try {
    await screen.getByText('Mesa').tap();
  } finally {
    ['uno', 'dos'].forEach(restore);
    await api.close();
  }
  expect(left).toHaveLength(2);
});

async function closes(log?: string[]) {
  const api = await openApi();
  try {
    await api.createArticle('Mesa', 9);
  } finally {
    log?.push('closed');
    await api.close();
  }
}

test('notes that it cleaned, if someone asks', async ({screen}) => {
  const log: string[] = [];
  await closes(log);
  expect(log).toHaveLength(1);
  await screen.getByText('Mesa').tap();
});

const state: {log: string[]} = {log: []};

test('notes that it cleaned, by another name', async ({screen}) => {
  const api = await openApi();
  try {
    await screen.getByText('Mesa').tap();
  } finally {
    const {log} = state;
    log.push('closed');
    await api.close();
  }
  expect(state.log).toHaveLength(1);
});

test('closes a till', async ({screen}) => {
  const api = await openApi();
  await api.close('1');
  try {
    await screen.getByText('Mesa').tap();
  } finally {
    await api.close('2');
    await api.close();
  }
  await screen.getByText('Caja cerrada').tap();
});

test('removes before the last cleanup', async ({screen}) => {
  const api = await openApi();
  try {
    try {
      await screen.getByText('Mesa').tap();
    } finally {
      await api.remove('articles', '4');
    }
  } finally {
    await screen.getByText('Sin artículos').tap();
  }
});

async function add({screen, name}: {screen: Screen; name: string}) {
  await screen.getByText(name).tap();
}

test('makes what it gives beside its fixtures', async ({screen}) => {
  const api = await openApi();
  await add({screen, name: await api.createArticle('Mesa', 9)});
  await add({screen, name: await screen.getByTestId('name').inputValue()});
});

test('looks at what is left when it fails', async ({screen}) => {
  const api = await openApi();
  const id = await api.createArticle('Mesa', 9);
  try {
    try {
      await screen.getByText('Mesa').tap();
    } finally {
      await api.remove('articles', id);
    }
  } catch {
    expect(await api.findArticles('Mesa')).toHaveLength(0);
  }
});

type Api = Awaited<ReturnType<typeof openApi>>;
let count = 0;
let seen = '';
function next() {
  count += 1;
  seen += `${count}-`;
  return seen;
}
const base = () => ({articleId: 'x', paidBy: 'cash'});
const one = () => ({articleId: 'x'});
async function make(api: Api) {
  return {articleId: await api.createArticle('Silla', 1), paidBy: 'cash'};
}

test('makes each thing once, and in its order', async ({screen}) => {
  const api = await openApi();
  await api.createOrder({...base(), paidBy: 'card'});
  await api.createOrder(await make(api));
  await api.createOrder({...(await make(api)), paidBy: 'card'});
  await api.createOrder({paidBy: await api.createArticle('Uno', 1), articleId: await api.createArticle('Dos', 2)});
  await api.createOrder({...base(), paidBy: await api.createArticle('Uno', 1), articleId: await api.createArticle('Dos', 2)});
  await api.createOrder({paidBy: next(), articleId: next()});
  await api.createOrder({paidBy: next(), articleId: seen});
  await api.createOrder({paidBy: ['a'].map(() => next()).join('-'), articleId: next()});
  await api.createOrder({paidBy: 'card '.trim(), ...one()});
  await add({screen, ...ARTICLE});
  await add({screen, ...ARTICLES[1]});
});

const ARTICLE = {name: 'Mesa', price: 9};
const ARTICLES = [ARTICLE, {name: 'Silla', price: 1}];

type Row = {name: string; timeout?: number};
const pick = async (screen: Screen, row: Row = {name: 'Mesa'}, marks: string[] = ['!'], end = `${row.name}.`) =>
  screen.getByText(row.name + marks.join('-') + end).tap({timeout: row.timeout});

test('leaves out what has a value by default', async ({screen}) => {
  await pick(screen);
  await pick(screen, {name: 'Silla', timeout: 5_000}, ['?'], 'x');
  await marked(screen);
  await marked(screen, ['b'], '2', 'y');
});

const MARKS = ['a', 'b'];
const END = 'z';
const marked = async (screen: Screen, marks: string[] = MARKS, number = next(), end = END) =>
  screen.getByText(marks.join(number) + end).tap();

const SHOPS = [{platform: 'web', name: 'shop'}];
const isShop = (shop: {name: string}) => shop.name === 'shop';

test('has a platform of its own, which is a value like the rest', async () => {
  const shop = {platform: 'web', name: 'shop'};
  expect(isShop(shop)).toBe(true);
  expect(SHOPS.some((one) => one.platform === 'web')).toBe(true);
});

const first = (sizes: number[], size = sizes[0]) => size;
const after = (size: number, next = size + 1, many = [size, next].length) => next + many;

test('makes a default only when nothing is given', async () => {
  expect(first([], 5)).toBe(5);
  expect(first([7])).toBe(7);
  expect(after(1)).toBe(4);
});

const sized = (sizes: number[], options: {size?: number; name?: string}) => {
  const {size = sizes[0], name = `n${next()}`} = options;
  return `${size} ${name}`;
};
const articleOf = async (api: Awaited<ReturnType<typeof openApi>>, options: {id?: string}) => {
  const {id = await api.createArticle('Mesa', 1)} = options;
  return id;
};

test('makes the default of a field only when it is missing', async () => {
  const api = await openApi();
  expect(sized([], {size: 5, name: 'Mesa'})).toBe('5 Mesa');
  expect(await articleOf(api, {id: 'mesa'})).toBe('mesa');
});

const countOf = (list?: string[]) => (list ?? []).length;

test('counts a list that may not be there', async () => {
  expect(countOf()).toBe(0);
  expect(countOf(['a', 'b'])).toBe(2);
});

const reads = (where: Readonly<Pick<Fixtures, 'platform'>>) => where.platform === 'ios';

test('gives the platform of the phone to a helper that only reads it', async ({platform}) => {
  const where = platform === 'ios' ? {platform} : undefined;
  if (where) expect(where!.platform === 'ios').toBe(true);
  expect(reads({platform})).toBe(platform === 'ios');
  const none = countOf();
  expect(none > 0 && platform === 'ios').toBe(none === 2);
});

const named = (one: {platform?: string; name: string}) => `${one.name} ${one.platform ?? 'none'}`;
const apart = ({platform = 'none', name}: {platform?: string; name: string}) => `${name} ${platform}`;

interface Place extends Pick<Fixtures, 'platform'> {
  name: string;
}

test('keeps the platform of the phone in a copy', async ({platform}) => {
  const where: Place = {platform, name: 'Mesa'};
  expect(named({...where, name: 'Silla'})).toBe(`Silla ${platform}`);
  expect(apart({...where})).toBe(`Mesa ${platform}`);
});

const maybeNames = (): string[] | undefined => ['a'];

test('gives a list that may not be there', async () => {
  expect(countOf(maybeNames())).toBe(1);
  const found = maybeNames();
  expect(countOf(found)).toBe(1);
});

const rowsOf = (on: boolean): {name: string}[] | undefined => (on ? [{name: 'Mesa'}] : undefined);

test('gives a list written there where it may be missing', async () => {
  expect((rowsOf(true) ?? []).length).toBe(1);
});

const pairOf = (): [string, string?] | undefined => ['Mesa'];
const nameAndSize = (pair: [string, string?]) => {
  const [name, size] = pair;
  return `${name} ${size ?? 'none'}`;
};
const only = (): [string] => ['Mesa'];

test('leaves out the last value of a tuple', async () => {
  expect(pairOf()).toBeDefined();
  expect(nameAndSize(['Mesa'])).toBe('Mesa none');
  const [name] = only();
  expect(name).toBe('Mesa');
});

const howMany = (make: () => string[] = () => ['Mesa']) => make().length;

test('gives a function with an empty list, or none', async () => {
  expect(howMany(() => [])).toBe(0);
  expect(howMany()).toBe(1);
});

const spell = (change: (one: string) => string) => change('Mesa');
const spellWith = (change: (one: string) => string) => spell(change);
const louder = (one: string) => one.toUpperCase();

test('gives a function on, and by its name', async () => {
  const twice = (one: string) => `${one}${one}`;
  expect(spellWith(twice)).toBe('MesaMesa');
  expect(spell(twice)).toBe('MesaMesa');
  expect(spell(louder)).toBe('MESA');
});

const noteOf = (): string | null => null;
const isLeftOut = (one?: string) => one === undefined;

test('compares with the only nothing that a value has', async () => {
  expect(noteOf()).toBeNull();
  expect(noteOf()).toBe(null);
  expect(isLeftOut()).toBe(true);
});

type Shape = {kind: 'round'; size: number} | {kind: 'long'; length: number};
const shapeOf = (): Shape => ({kind: 'round', size: 1});

test('compares a field that only some objects have', async () => {
  expect(shapeOf()).toMatchObject({size: 1});
});

const placesOf = (): {branch: string | null}[] => [{branch: null}];

test('asks for the first of a list that may be empty', async () => {
  const one = placesOf()[0]?.branch;
  expect(one ?? 'none').toBe('none');
  expect(one).not.toBe('Mesa');
  expect(placesOf()[0].branch).toBeNull();
});

type Note = {id: string; text?: string};
const notesOf = (): Note[] => [{id: 'Mesa'}];
const noteWith = (id: string) => notesOf().find((one) => one.id === id);
const doing = (act: () => void) => act();

test('gives a function that changes nothing, and one that calls another', async () => {
  let count = 0;
  const add = () => {
    count += 1;
  };
  const twice = () => {
    add();
    add();
  };
  doing(twice);
  expect(count).toBe(2);
  const all = notesOf();
  const still = () => {
    expect(all.length).toBe(1);
  };
  doing(still);
});

test('compares an object of a list that a call gives', async () => {
  expect(notesOf()[0]).toMatchObject({id: 'Mesa'});
});

test('waits for a value that may not be there', async () => {
  await expect.poll(async () => noteWith('Mesa')?.id).toBe('Mesa');
});

const joined = (all: (string | undefined)[]) => all.map((one) => one ?? '-').join('');
const countOne = (all: (string | undefined)[]) => {
  let count = 0;
  for (const one of all) if (one === 'Mesa') count += 1;
  return count;
};

test('reads a list where some may be missing', async () => {
  expect(joined([])).toBe('');
  expect(countOne([])).toBe(0);
});

const oneOrOther = (): ('Mesa' | null)[] | ('Silla' | null)[] => [];
const withNothing = (): (string | null)[] => [null];

test('compares two kinds of list', async () => {
  expect(oneOrOther()).not.toEqual(withNothing());
});

const totalOf = (): number | null => null;

test('waits for a number and an object that may not be there', async () => {
  await expect.poll(() => totalOf()).toBeNull();
  await expect.poll(() => noteWith('Mesa')).toMatchObject({id: 'Mesa'});
});

const fourTimes = (act: () => void) => {
  const twice = () => {
    act();
    act();
  };
  doing(twice);
  twice();
};

test('gives a function that a helper calls inside another', async () => {
  let count = 0;
  fourTimes(() => {
    count += 1;
  });
  expect(count).toBe(4);
});

const firstThere = (all: (string | undefined)[]) => all.find((one) => one !== undefined) ?? 'none';
const placeOfOne = (all: number[]) => {
  let place = -1;
  for (const [index, one] of all.entries()) if (one === 1) place = index;
  return place;
};

test('looks for one in a list', async () => {
  expect(firstThere([])).toBe('none');
  expect(placeOfOne([3, 1])).toBe(1);
});

test('looks at what a function changes after the last call', async () => {
  let calls = 0;
  const call = () => {
    calls += 1;
  };
  call();
  for (const one of ['Mesa', 'Silla']) if (one === 'Mesa') call();
  expect(calls).toBe(2);
  calls = 5;
  expect(calls).toBe(5);
});

test('denies an object that may not be there', async () => {
  expect(noteWith('Mesa')).not.toMatchObject({id: 'Silla'});
  await expect.poll(() => noteWith('Mesa')).not.toMatchObject({id: 'Silla'});
  expect(noteWith('Silla')).not.toEqual({id: 'Mesa', text: undefined});
});

const sizeThen = (size: number, act: () => void) => {
  act();
  return size;
};

test('gives a function that calls another, and what was there before', async () => {
  const seen: string[] = [];
  const see = (one: string) => {
    seen.push(one);
  };
  doing(() => {
    see('Mesa');
    see('Silla');
  });
  expect(seen).toHaveLength(2);
  const size = sizeThen(seen.length, () => {
    seen.push('Barra');
  });
  expect(size).toBe(2);
});

const writeThen = (text: string, act: () => void) => {
  act();
  return text;
};

test('gives what it makes of a list beside a function that changes it', async () => {
  const seen = ['Mesa', 'Silla'];
  const before = writeThen(seen.join(','), () => {
    seen.push('Barra');
  });
  expect(before).toBe('Mesa,Silla');
  expect(seen).toHaveLength(3);
});

const listThen = (all: string[], act: () => void) => {
  act();
  return all.join(',');
};

test('gives another list beside a function that changes the first', async () => {
  const seen = ['Mesa'];
  const before = listThen(seen.slice(0), () => {
    seen.push('Silla');
  });
  expect(before).toBe('Mesa');
});

test('gives what a number chooses beside a function that changes it', async () => {
  const seen = ['Mesa', 'Silla'];
  let place = 0;
  const before = writeThen(seen[place], () => {
    place += 1;
  });
  expect(before).toBe('Mesa');
  expect(place).toBe(1);
});

const loud = (all: string[]) => all.map((one) => `${one}!`);

test('changes a list after reading it', async () => {
  const seen = ['Mesa'];
  const before = loud(seen);
  const first = seen[0];
  seen.push('Silla');
  const alias = seen;
  expect(before).toEqual(['Mesa!']);
  expect(first).toBe('Mesa');
  expect(alias).toHaveLength(2);
});

test('makes a list each time', async () => {
  const rows: string[][] = [];
  for (const one of ['Mesa', 'Silla']) {
    const row: string[] = [];
    row.push(one);
    rows.push(row);
  }
  expect(rows).toHaveLength(2);
});

test('joins numbers', async () => {
  const sizes = [1, 2.5];
  sizes.push(3);
  expect(sizes.join('-')).toBe('1-2.5-3');
});

test('fills rows in groups', async () => {
  const rows: string[][] = [];
  let batch: string[] = [];
  for (const one of ['Mesa', 'Silla', 'Barra']) {
    batch.push(one);
    if (batch.length === 2) {
      rows.push(batch);
      batch = [];
    }
  }
  rows.push(batch);
  expect(rows).toHaveLength(2);
});

test('reads a list through a function before changing it', async () => {
  const seen = ['Mesa', 'Silla'];
  const get = () => seen;
  expect(get()).toHaveLength(2);
  seen.push('Barra');
  expect(seen).toHaveLength(3);
});

test('gives the variable another list each time', async () => {
  const rows: string[][] = [];
  let row: string[] = [];
  for (const one of ['Mesa', 'Silla']) {
    row = [];
    for (const end of ['a', 'b']) row.push(`${one} ${end}`);
    rows.push(row);
  }
  expect(rows).toHaveLength(2);
});

test('takes a list apart before changing it', async () => {
  const seen = ['Mesa', 'Silla'];
  const [first] = seen;
  seen.push('Barra');
  expect(first).toBe('Mesa');
  expect(seen).toHaveLength(3);
});

const loudAgain = (all: string[]) => {
  const input = all;
  return input.map((one) => `${one}!`);
};

test('changes a list after a helper named it again', async () => {
  const seen = ['Mesa'];
  const said = loudAgain(seen);
  seen.push('Silla');
  said.push('Barra');
  expect(said).toEqual(['Mesa!', 'Barra']);
});

test('writes an amount that ends in half a cent', async () => {
  const total = 2.5 * 1.25;
  expect(total.toFixed(2)).toBe('3.13');
  expect(`${total.toFixed(1)}€`).toBe('3.1€');
});

const copyOfAny = (all?: string[]) => all?.slice() ?? [];

test('changes a copy of a list that may not be there', async () => {
  const seen = ['Mesa'];
  const copied = copyOfAny(seen);
  copied.push('Silla');
  expect(copied).toEqual(['Mesa', 'Silla']);
  expect(seen).toHaveLength(1);
});

test('leaves out what the data can go without', async ({screen}) => {
  const api = await openApi();
  const {id} = await api.createOrder({articleId: '1'});
  await api.noteOrder(id);
  await api.noteOrder(id, 'Mesa');
  await api.tagOrder(id, null);
  await api.moveOrder(id, undefined);
  await api.noteOrder(id, (await screen.getByTestId('note').textContent())!);
  const stock = await openStock();
  expect(await stock.countIn('Barra')).toBe(1);
});

test('compares numbers that say no type', async ({screen}) => {
  const shift = -2.5;
  expect(Math.abs(shift)).toBe(2.5);
  const rows = await screen.getByTestId('row').allTextContents();
  const place = [1, 2, 3].indexOf(rows.length);
  expect([1, 2, 3].includes(place)).toBe(true);
  expect(Math.max(0, Math.min(place, rows.length, 2))).toBe(2);
  const shown = [await screen.getByText('Mesa').isVisible(), true];
  expect(shown.includes(false)).toBe(false);
});

test('reads a price that may be no number', async ({screen}) => {
  const price = async () => Number(await screen.getByTestId('price').textContent() ?? '');
  const before = await price();
  if (!before) throw new Error('there is no price');
  await screen.getByText('Mesa').tap();
  expect(await price()).not.toBe(before);
  await expect.poll(() => price()).not.toBe(before);
  expect(await price()).not.toBe(3);
});

test('compares lists of every kind', async ({screen}) => {
  const prices = async () => (await screen.getByTestId('price').allTextContents()).map((one) => Number(one));
  await expect.poll(() => prices()).toEqual([1, 2.5]);
  const few = [1, 2.5];
  expect(few).toEqual(await prices());
  for (const row of [few, await prices()]) expect(row).toEqual([1, 2.5]);
  for (const names of [['Silla'], ['Mesa']]) expect(names).not.toEqual(['Banco']);
});

for (const name of ['Silla', 'Mesa']) {
  test(`orders ${name}`, async () => {
    const api = await openApi();
    await api.createOrder({articleId: name});
  });
}
