// What has no equivalent: each test stays in review, with the line that stops it.
import {parse} from 'untyped-lib';
import {describe, test, type Device} from '@e2e-dev/mobile';
import {expect, type Screen} from 'e2e';
import {openApi, openStock, readStock} from './support/api.ts';
import * as links from './support/links.ts';
import {openStock as openBar} from './support/stock.ts';
import {endEditing, type Fixtures} from './support/steps.ts';

test('reads data over HTTP that the profile leaves out', async ({screen}) => {
  await screen.getByText(String(await readStock())).tap();
});

test('looks ahead', async ({screen}) => {
  await screen.getByText(/^Pago(?!s)/).tap();
});

test('is not selected', async ({screen}) => {
  await expect(screen.getByTestId('tab')).not.toBeSelected();
});

test('has no radio', async ({screen}) => {
  await screen.getByRole('radio').tap();
});

test('turns the network off', async ({device}) => {
  await device.setAirplaneMode(true);
});

test('skips by what is on the screen', async ({screen}) => {
  test.skip(await screen.getByText('Vacío').isVisible(), 'nothing to look at');
  await screen.getByTestId('row').tap();
});

describe('an order', {serial: true}, () => {
  test('is made', async ({screen}) => {
    await screen.getByText('Pedir').tap();
  });
  test('is cancelled', async ({screen}) => {
    await screen.getByText('Anular').tap();
  });
});

describe('a receipt', {serial : true}, () => {
  test('is sent', async ({screen}) => {
    await screen.getByText('Enviar').tap();
  });
  test('is read', async ({screen}) => {
    await screen.getByText('Leer').tap();
  });
});

test('asks for another platform', async ({device}) => {
  await endEditing({device, platform: 'web'});
});

test('asks for another platform in quotes', async ({device}) => {
  await endEditing({device, 'platform': 'web'});
});

test('chooses the platform', async ({device, platform, screen}) => {
  const seen = await screen.getByText('Web').isVisible();
  await endEditing(seen ? {device, platform} : {device, platform: 'web'});
});

const isWeb = ({platform}: {platform: string}) => platform === 'web';
const back = ({platform}: {platform: string} = {platform: 'web'}) => platform === 'web';

test('gives the platform of a variable', async ({screen}) => {
  const web = {platform: 'web'};
  if (isWeb(web)) await screen.getByText('Web').tap();
});

test('leaves the platform to the helper', async ({screen}) => {
  if (back()) await screen.getByText('Web').tap();
});

test('takes apart a platform of its own', async ({device, screen}) => {
  const {device: phone, platform: target} = {device, platform: 'web'};
  await phone.dismissKeyboard();
  if (target === 'web') await screen.getByText('Web').tap();
});

test('has a platform of its own by default', async ({device, screen}) => {
  const isIos = ({device: phone, platform: target} = {device, platform: 'ios'}) => !!phone && target === 'ios';
  if (isIos()) await screen.getByText('Web').tap();
});

async function goBack({device, platform = 'android'}: {device: Device; platform?: string}) {
  if (platform === 'android') await device.dismissKeyboard();
}
async function hide(device: Device, platform?: string) {
  if (platform === undefined) await device.dismissKeyboard();
}

test('may not give the platform', async ({device}) => {
  await goBack({device});
});

test('gives the platform to who may not have it', async (fixtures) => {
  await goBack(fixtures);
});

test('leaves out the platform', async ({device}) => {
  await hide(device);
});

test('uses a function that is only declared', async ({screen}) => {
  await screen.getByText(parse('x')).tap();
});

test('waits inside a comparison', async ({screen}) => {
  const names = await screen.getByTestId('row').allTextContents();
  expect(names).toContain(await screen.getByTestId('name').inputValue());
});

test('waits for another one', async ({screen}) => {
  const api = await openApi();
  const refund = (await api.refundOf('1')) ?? (await api.refundOf('2'));
  if (refund) await screen.getByText(refund.number).tap();
});

test('waits to compare with a poll', async ({screen}) => {
  await expect.poll(() => screen.getByTestId('row').count()).toBe(await screen.getByTestId('other').count());
});

test('taps with an option of its own', async ({screen}) => {
  const strength = {momentum: Math.random() > 0.5 ? 'slow' : 'fast'} as const;
  await screen.getByTestId('row').swipe({direction: 'up', ...strength});
});

const shared = ['uno', 'dos'];
const turned = (list: string[]) => list.reverse();

test('turns a list of someone else', async ({screen}) => {
  await screen.getByText(turned(shared)[0]).tap();
});

const sale: {taps: string[]; more?: string[]} = {taps: ['uno'], more: ['dos']};

test('turns the list of an object', async ({screen}) => {
  const {taps} = sale;
  taps.reverse();
  await screen.getByText(taps[0]).tap();
});

test('adds to the list of an object, if it has one', async ({screen}) => {
  const list = sale.more ?? [];
  list.push('tres');
  await screen.getByText(list[0]).tap();
});

test('reads a number that may not be there', async () => {
  const api = await openApi();
  const [first] = await api.findArticles('Silla');
  const price = first.attributes?.price;
  expect(Number(price)).toBe(0);
});

test('cuts a text in letters', async ({screen}) => {
  for (const letter of 'uno'.split('')) await screen.getByText(letter).tap();
});

test('cleans with a variable from outside', async ({screen}) => {
  const api = await openApi();
  let id = '';
  try {
    await screen.getByText('Mesa').tap();
  } finally {
    for (id of ['1', '2']) await api.remove('articles', id);
    await api.close();
  }
});

const web = (device: Device) => ({device, platform: 'web'});
async function prepare({device, screen, platform}: {device: Device; screen: Screen; platform: string}) {
  await screen.getByText('Entrar').tap();
  return {device, platform};
}

test('takes its fixtures from a function', async ({device, screen}) => {
  const {platform} = web(device);
  if (platform === 'web') await screen.getByText('Web').tap();
});

test('asks a function for the platform', async ({device, screen}) => {
  if (web(device).platform === 'web') await screen.getByText('Web').tap();
});

test('takes its fixtures from steps', async (fixtures) => {
  const {device} = await prepare(fixtures);
  await device.dismissKeyboard();
});

test('uses what the steps give', async (fixtures) => {
  await (await prepare(fixtures)).device.dismissKeyboard();
});

test('passes on what the steps give', async (fixtures) => {
  await endEditing(await prepare(fixtures));
});

test('makes something with its fixtures', async (fixtures) => {
  const api = await openApi();
  await endEditing({...fixtures, ...{articleId: await api.createArticle('Mesa', 9)}});
});

type Opens = {openLink(url: string): Promise<void>};
const openShop = async (device: Opens) => device.openLink('shop:///home');

test('writes a device', async ({device, screen}) => {
  await openShop({
    openLink: async (url) => {
      await screen.getByText('Compartir').tap();
      await device.openLink(url);
    }
  });
});

test('writes a device with a method', async ({device, screen}) => {
  const phone = {
    async openLink(url: string) {
      await screen.getByText('Compartir').tap();
      await device.openLink(url);
    }
  };
  await openShop(phone);
});

const nowhere: Opens = {openLink: async () => {}};

test('uses a device of the file', async () => {
  await openShop(nowhere);
});

test('uses a device of the file by itself', async () => {
  await nowhere.openLink('shop:///home');
});

test('changes its device', async ({device, screen}) => {
  let phone: Opens = device;
  phone = {openLink: async (url) => screen.getByText(url).tap()};
  await phone.openLink('shop:///home');
});

test('gives a function as a device', async ({screen}) => {
  const openLink = async (url: string) => screen.getByText(url).tap();
  await openShop({openLink});
});

const phones: Opens[] = [{openLink: async () => {}}];

test('uses one of the devices of the file', async () => {
  await openShop(phones[0]);
});

async function add({screen, name}: {screen: Screen; name: string}) {
  await screen.getByText(name).tap();
}

test('makes something and gives another', async ({screen}) => {
  const api = await openApi();
  await add({screen, ...{name: await api.createArticle('Mesa', 9)}, name: 'Mesa'});
});

test('opens a link with a function of the suite', async () => {
  await links.openLink('shop:///home');
});

async function find(screen: Screen, options: {name?: string} = {}) {
  await addAll({screen, name: 'Mesa', ...options});
}
async function addAll({screen, name}: {screen: Screen; name?: string}) {
  if (name) await screen.getByText(name).tap();
}

test('has a default for what it may not be given', async ({screen}) => {
  await find(screen);
});

test('waits for a time that may not be given', async ({screen}) => {
  const slow = async (options: {timeout?: number} = {}) => screen.getByText('Mesa').tap({timeout: 60_000, ...options});
  await slow();
});

const some = async () => ({articleId: 'x'});

test('makes something before what a call gives', async () => {
  const api = await openApi();
  await api.createOrder({paidBy: await api.createArticle('Mesa', 9), ...(await some())});
});

async function sell({screen, name, price}: {screen: Screen; name: string; price: string}) {
  await screen.getByText(name + price).tap();
}
const priced = async (screen: Screen) => ({price: await screen.getByTestId('price').textContent()});

test('gives a helper two values that wait, in another order', async ({screen}) => {
  const api = await openApi();
  await sell({screen, price: await api.createArticle('Uno', 1), name: await api.createArticle('Dos', 2)});
});

async function order({articleId}: {articleId: string}) {
  const api = await openApi();
  await api.createOrder({articleId});
}

test('gives a helper what it does not take', async ({screen}) => {
  await order({articleId: '1', ...(await priced(screen))});
});

test('gives a helper two values that wait, over the ones of an object', async ({screen}) => {
  const api = await openApi();
  const sold = {name: 'Mesa', price: '9'};
  await sell({screen, ...sold, price: await api.createArticle('Uno', 1), name: await api.createArticle('Dos', 2)});
});

describe('with helpers of its own', () => {
  const phone = {openLink: async (url: string) => console.log(url)};

  test('opens a link with a helper of its group', async () => {
    await phone.openLink('shop:///home');
  });
});

async function longer(screen: Screen, name: string) {
  name += '!';
  await screen.getByText(name).tap();
}
async function trimmed(screen: Screen, name: string) {
  name = name.trim();
  await screen.getByText(name).tap();
}

test('adds to what a helper is given', async ({screen}) => {
  await longer(screen, 'Mesa');
});

test('gives another value to what a helper is given', async ({screen}) => {
  await trimmed(screen, 'Mesa');
});

test('adds to what a loop gives', async ({screen}) => {
  for (let one of ['a', 'b']) {
    one += '!';
    await screen.getByText(one).tap();
  }
});

const named = {name: 'stub', openLink: async (url: string) => console.log(url)};

test('uses a device of the file that has a name', async () => {
  await openShop(named);
});

type Plain = {name: string; price: number};
type Placed = {name: string; price: number; device: Opens};
const cheap = ({price}: Plain) => price < 10;
const place = async ({name, price, device}: Placed) => (cheap({name, price}) ? openShop(device) : undefined);

test('gives a device of the file beside the fields of another type', async () => {
  await place({name: 'Mesa', price: 9, device: named});
});

const visit = async ({device}: {device: Opens}) => openShop(device);

test('gives a device of the file in an object', async () => {
  await visit({device: named});
});

let last = '';
function next() {
  last += '1';
  return last;
}

test('gives a helper two values that count, in another order', async ({screen}) => {
  await sell({screen, price: next(), name: next()});
});

test('gives a helper a value read after it changes', async ({screen}) => {
  await sell({screen, price: next(), name: last});
});

test('reads what a call changes next', async () => {
  const api = await openApi();
  const made = () => ({articleId: next()});
  await api.createOrder({paidBy: last, ...made()});
});

test('gives a helper a list that another value fills', async ({screen}) => {
  const made: string[] = [];
  const make = (text: string) => {
    made.push(text);
    return text;
  };
  await sell({screen, price: make('9'), name: made.join('-')});
});

type Category = {name: string; parent?: Category};
const open = async (screen: Screen, category: Category) => screen.getByText(category.name).tap();

test('uses a type that has itself inside', async ({screen}) => {
  await open(screen, {name: 'Mesas', parent: {name: 'Muebles'}});
});

test('asks a device of the file what it runs on', async ({screen}) => {
  if (fake.platform === 'android') await screen.getByText('Mesa').tap();
});
const fake = {platform: 'android' as const, name: 'stub', openLink: async (url: string) => console.log(url)};

type Json = string | number | boolean | null | Json[] | {[key: string]: Json};
const print = async (screen: Screen, json: Json) => screen.getByText(JSON.stringify(json)).tap();

test('uses a type that is a list of itself', async ({screen}) => {
  await print(screen, ['Mesa']);
});

const maybe = async (screen: Screen, given: {name: string; device?: Opens}) => screen.getByText(given.name).tap();

test('gives an object that may have a device', async ({screen}) => {
  await maybe(screen, {name: 'Mesa'});
});

const {platform} = fake;

test('asks a platform of the file, taken apart', async ({screen}) => {
  if (platform === 'android') await screen.getByText('Mesa').tap();
});

interface Where extends Pick<Fixtures, 'platform'> {
  name: string;
}
const isShop = (where: Where) => where.platform === 'web' && where.name === 'shop';

test('gives a helper another platform beside a name', async () => {
  expect(isShop({platform: 'web', name: 'shop'})).toBe(true);
});

test('gives a helper another platform in a constant', async () => {
  const where = {platform: 'web', name: 'shop'};
  expect(isShop(where)).toBe(true);
});

test('gives a helper what a callback counts, in another order', async ({screen}) => {
  await sell({screen, price: ['a'].map(() => next()).join('-'), name: next()});
});

const FIRST = {name: 'Mesa'};
const show = async (screen: Screen, one: {name: string} = FIRST) => screen.getByText(one.name).tap();

test('has an object of the file by default', async ({screen}) => {
  await show(screen);
});

const shops = [{platform: 'web', name: 'shop'}];

test('asks the platform of what a list gives, by another type', async () => {
  expect(shops.some((shop: {platform: string}) => shop.platform === 'web')).toBe(true);
});

const label = async (screen: Screen, name: string | null = 'Mesa') => screen.getByText(name ?? 'nada').tap();

test('gives null where there is a default', async ({screen}) => {
  await label(screen, null);
});

test('declares another platform as the one of the phone', async () => {
  const shop = {platform: 'web', name: 'shop'};
  const where: Where = shop;
  expect(isShop(where)).toBe(true);
});

const findShop = async () => ({platform: 'web', name: 'shop'});

test('takes another platform from a call', async () => {
  const where: Where = await findShop();
  expect(where.platform === 'web').toBe(true);
});

test('has another platform in a list', async () => {
  const found = [{platform: 'web', name: 'shop'}];
  const all: Where[] = found;
  expect(all.some((where) => where.platform === 'web')).toBe(true);
});

test('says with `as` that another platform is the one of the phone', async () => {
  const shop = {platform: 'web', name: 'shop'};
  expect((shop as Where).platform === 'web').toBe(true);
});

const namesOf = (all: {name: string}[]) => all.map((one) => one.name).join('-');

test('gives a list whose objects have more fields', async () => {
  const rows = [{name: 'Mesa', price: 1}];
  expect(namesOf(rows)).toBe('Mesa');
});

test('gives a function by its name', async () => {
  const where = [{platform: 'web', name: 'shop'}];
  expect(where.some(isOnline)).toBe(true);
});
const isOnline = (one: {platform: string}) => one.platform === 'web';

const PLACES: Where[] = [{platform: 'web', name: 'shop'}, {platform: 'ios', name: 'Mesa'}];
for (const place of PLACES) {
  test(`gives the platform of a table, ${place.name}`, async () => {
    expect(isShop(place)).toBe(true);
  });
}

test('stops by the platform that a call gives', async ({screen}) => {
  const where: Where = await findShop();
  if (where.platform !== 'web') return;
  await screen.getByText('Mesa').tap();
});

const findWhere = async (): Promise<Where> => {
  const shop = {platform: 'web', name: 'shop'};
  return shop;
};

test('stops by the platform that an async helper gives', async ({screen}) => {
  const where = await findWhere();
  if (where.platform !== 'web') return;
  await screen.getByText('Mesa').tap();
});

test('looks for a platform in a table of the file', async () => {
  expect(PLACES.some((place) => place.platform === 'web')).toBe(true);
});

const namesIn = (all?: {name: string}[]) => (all ?? []).map((one) => one.name).join('-');
const maybeRows = (): {name: string; price: number}[] | undefined => [{name: 'Mesa', price: 1}];

test('gives a list that may not be there, with more fields', async () => {
  expect(namesIn(maybeRows())).toBe('Mesa');
});

const isStill = (where: Readonly<Where>) => where.platform === 'web';

test('gives another platform to a helper that only reads it', async () => {
  expect(isStill(await findShop())).toBe(true);
});

const note = (one: {platform?: string; name: string}) => `${one.name} ${one.platform ?? 'none'}`;

test('gives the platform of the phone where one may be missing', async ({platform}) => {
  const where: Where = {platform, name: 'shop'};
  expect(note(where)).toBe('shop ios');
});

const seek = async (screen: Screen, what?: string | RegExp) => {
  if (what) await screen.getByText(what).tap();
};

test('looks for a text or a pattern that may not be given', async ({screen}) => {
  await seek(screen);
});

interface PhoneShop extends Where {
  kind: 'phone';
}
const copyOf = (where: PhoneShop | {kind: 'plain'; name: string}) => note({...where});

test('copies an object that only sometimes has a platform', async () => {
  expect(copyOf({kind: 'plain', name: 'Mesa'})).toBe('Mesa none');
});

test('looks inside for a text or a pattern that may not be given', async ({screen}) => {
  const inner = async (what?: string | RegExp) => {
    if (what) await screen.getByText(what).tap();
  };
  await inner('Mesa');
});

interface MaybeWhere extends Partial<Pick<Fixtures, 'platform'>> {
  name: string;
}
const copyMaybe = (where: MaybeWhere) => note({...where});

test('copies an object whose platform may be missing', async () => {
  expect(copyMaybe({name: 'Mesa'})).toBe('Mesa none');
});

const each = async (screen: Screen, all: (string | RegExp)[]) => {
  for (const one of all) await screen.getByText(one).tap();
};

test('gives texts to a list of texts or patterns', async ({screen}) => {
  await each(screen, ['Mesa', 'Silla']);
});

const PLAIN = {name: 'Silla'};
const copyOr = (where?: Where) => {
  const found = where ?? PLAIN;
  return note({...found});
};

test('copies one of two objects, and only one has a platform', async () => {
  expect(copyOr()).toBe('Silla none');
});

const copyEach = (on: boolean, all: Where[]) => (on ? all : [PLAIN]).map((one) => note({...one})).join('-');

test('copies the objects of one of two lists', async ({platform}) => {
  expect(copyEach(true, [{platform, name: 'shop'}])).toBe('shop ios');
});

const filled = (all: (string | undefined)[]) => all.filter((one) => one !== undefined).length;

test('gives texts to a list where some may be missing', async () => {
  expect(filled(['Mesa', 'Silla'])).toBe(2);
});

const oneOrMore = (): [string, ...string[]] => ['Mesa', 'Silla'];
const onlyOne = (): [string] => ['Mesa'];

test('takes apart a tuple with any number of values', async () => {
  const [name] = oneOrMore();
  expect(name).toBe('Mesa');
});

test('keeps a tuple as one with more values', async () => {
  const made = onlyOne();
  const all: [string, string?] = made;
  const [name] = all;
  expect(name).toBe('Mesa');
});

const countRows = (all: Record<string, unknown>[]) => all.length;
type NamedRow = {name: string};
const namedRows = (): NamedRow[] => [{name: 'Mesa'}];

test('gives objects to a list of any data', async () => {
  expect(countRows(namedRows())).toBe(1);
});

const runs = (make: () => (string | undefined)[]) => make().length;

test('gives a function whose list has other things', async () => {
  expect(runs(() => ['Mesa'])).toBe(1);
});

const runsOne = (make: () => (string | undefined)[] = () => ['Mesa']) => make().length;

test('leaves out a function whose list has other things', async () => {
  expect(runsOne()).toBe(1);
});

const maybeAll = (): (string | undefined)[] => [];

test('compares two lists of other things', async () => {
  expect(maybeAll()).not.toEqual(['Mesa']);
});

const actOn = (act: (one: string) => void) => act('Mesa');
const nothing = () => {};

test('gives by its name a function that takes fewer things', async () => {
  actOn(nothing);
});

const quiet = async () => false;
const waits = async (screen: Screen, done: () => Promise<boolean> = quiet) => {
  await screen.getByText('Mesa').tap();
  return done();
};

test('gives by its name a function that takes the phone in Rust', async ({screen}) => {
  await waits(screen);
});

const nameOf = ({name}: NamedRow) => name;
const useRow = (read: (row: NamedRow) => string) => read({name: 'Mesa'});

test('gives by its name a function that takes an object apart', async () => {
  expect(useRow(nameOf)).toBe('Mesa');
});

const sizeOf = (): [string, string?] => ['Mesa'];

test('tells what was left out from null', async () => {
  const [, size] = sizeOf();
  expect(size).not.toBe(null);
});

const isNothing = (one?: string | null) => one === null;

test('asks for null where undefined goes too', async () => {
  expect(isNothing()).toBe(false);
});

const branches = (): {branch: string | null}[] => [];

test('asks for null in the first of a list that may be empty', async () => {
  expect(branches()[0]?.branch).not.toBeNull();
});

const until = (act: () => boolean) => {
  while (!act()) {
    // Again.
  }
};

test('gives a function that changes a variable and gives a value', async () => {
  let count = 0;
  until(() => {
    count += 1;
    return count > 2;
  });
  expect(count).toBe(3);
});

const firstBranch = (all: {branch: string | null}[]) => {
  const one = all[0]?.branch;
  return one;
};

test('gives the first of a list that may be empty', async () => {
  expect(firstBranch([])).not.toBeNull();
});

const isThere = (all: (string | undefined)[]) => all.includes('Mesa');

test('looks for a value in a list where some may be missing', async () => {
  expect(isThere([])).toBe(false);
});

const owners = (): {owner: {name: string} | null}[] => [];

test('asks for null in an object of a list that may be empty', async () => {
  expect(owners()[0]?.owner).not.toBeNull();
});

type Ticket = {kind: 'open'; note: string | null} | {kind: 'closed'; total: number};
const ticketOf = (): Ticket => ({kind: 'closed', total: 1});

test('asks for null in a field that only some objects have', async () => {
  expect(ticketOf()).not.toMatchObject({note: null});
});

const inTurn = (one: () => void, other: () => void) => {
  one();
  other();
};

test('gives twice at once a function that changes a variable', async () => {
  let turns = 0;
  const turn = () => {
    turns += 1;
  };
  inTurn(turn, turn);
  expect(turns).toBe(2);
});

type Seat = {place: {note: string | null}} | {place: {note?: string}};
const seatOf = (): Seat => ({place: {}});

test('asks for null inside an object that each kind has in its own way', async () => {
  expect(seatOf()).not.toMatchObject({place: {note: null}});
});

const numbered = (all: string[]) => all.map((one, index) => `${one}${index}`).join('');

test('gives each one with its position', async () => {
  expect(numbered(['Mesa'])).toBe('Mesa0');
});

const written = (all: string[]) => all.filter((one) => one).length;

test('leaves the empty ones out', async () => {
  expect(written(['Mesa', ''])).toBe(1);
});

test('looks at what a function changes between two calls', async () => {
  let calls = 0;
  const call = () => {
    calls += 1;
  };
  call();
  expect(calls).toBe(1);
  call();
});

test('gives two functions that change the same variable', async () => {
  let calls = 0;
  inTurn(
    () => {
      calls += 1;
    },
    () => {
      calls += 1;
    }
  );
  expect(calls).toBe(2);
});

type Order = {id: string; note?: string};
const orderOf = (): Order => ({id: 'Mesa'});

test('asks for a field that holds undefined', async () => {
  expect(orderOf()).toMatchObject({note: undefined});
});

test('gives two functions that call the same one', async () => {
  const seen: string[] = [];
  const see = (one: string) => {
    seen.push(one);
  };
  inTurn(
    () => see('Mesa'),
    () => see('Silla')
  );
  expect(seen).toHaveLength(2);
});

const textThen = (text: string, act: () => void) => {
  act();
  return text;
};

test('gives a text beside a function that changes it', async () => {
  let text = 'Mesa';
  const before = textThen(text, () => {
    text += ' 1';
  });
  expect(before).toBe('Mesa');
});

const listThen = (all: string[], act: () => void) => {
  act();
  return all;
};

test('gives a list that may be the one that a function changes', async () => {
  const seen = ['Mesa'];
  const all = listThen(seen.length > 0 ? seen : [], () => {
    seen.push('Silla');
  });
  expect(all).toHaveLength(2);
});

test('changes a list that has another name', async () => {
  const seen = ['Mesa'];
  const alias = seen;
  seen.push('Silla');
  expect(alias).toHaveLength(2);
});

const sameList = (all: string[]) => all;

test('changes a list that a helper gave back', async () => {
  const seen = ['Mesa'];
  const again = sameList(seen);
  seen.push('Silla');
  expect(again).toHaveLength(2);
});

const lists = [['Mesa'], ['Silla']];

test('joins lists', async () => {
  expect(lists.join('-')).toBe('Mesa-Silla');
});

type Bag = {id: string; tags: string[]};
const tagsOf = (bag: Bag) => bag.tags;

test('changes a list that came out of an object', async () => {
  const seen = ['Mesa'];
  const tags = tagsOf({id: 'Barra', tags: seen});
  seen.push('Silla');
  expect(tags).toHaveLength(2);
});

test('changes a list that it turned around', async () => {
  const seen = ['Mesa'];
  const back = seen.reverse();
  seen.push('Silla');
  expect(back).toHaveLength(2);
});

test('changes a list through the function that gives it', async () => {
  const seen = ['Mesa'];
  const get = () => seen;
  const back = get();
  back.push('Silla');
  expect(seen).toHaveLength(2);
});

const keptLists: string[][] = [];
const keepList = (one: string[]) => {
  keptLists.push(one);
};

test('changes a list that a helper stored', async () => {
  const seen = ['Mesa'];
  keepList(seen);
  seen.push('Silla');
  expect(keptLists[0]).toHaveLength(2);
});

test('changes a list again before giving the variable another', async () => {
  const rows: string[][] = [];
  let batch: string[] = [];
  for (const group of lists) {
    for (const one of group) {
      batch.push(one);
      rows.push(batch);
    }
    batch = [];
  }
  expect(rows).toHaveLength(2);
});

const firstList = (rows: string[][]) => rows[0];

test('changes a list that a helper took out of another', async () => {
  const rows = [['Mesa']];
  const first = firstList(rows);
  first.push('Silla');
  expect(rows[0]).toHaveLength(2);
});

test('changes a list through a function that names it again', async () => {
  const seen = ['Mesa'];
  const get = () => {
    const saved = seen;
    return saved;
  };
  const back = get();
  back.push('Silla');
  expect(seen).toHaveLength(2);
});

const copyBag = (all: string[]): Bag => {
  const box = {tags: all};
  return {...box, id: 'Barra'};
};

test('changes a list that a helper spread in an object', async () => {
  const seen = ['Mesa'];
  const bag = copyBag(seen);
  seen.push('Silla');
  expect(bag.tags).toHaveLength(2);
});

const listsByName = new Map<string, string[]>();
const listOf = (name: string) => listsByName.get(name) ?? [];

test('changes a list that a helper read from a Map', async () => {
  listsByName.set('Barra', ['Mesa']);
  const seen = listOf('Barra');
  seen.push('Silla');
  expect(listOf('Barra')).toHaveLength(2);
});

test('gives a null to the data', async () => {
  const api = await openApi();
  await api.noteOrder('1', null);
});

test('gives the data something that may be null', async () => {
  const api = await openApi();
  const {note} = await api.storedOrder('1');
  await api.noteOrder('1', note);
});

test('opens a client of one account', async () => {
  const stock = await openStock('second');
  expect(await stock.countIn('Barra')).toBe(1);
});

test('asks two clients for the same', async () => {
  const stock = await openStock();
  expect(await stock.findArticles('Silla')).toHaveLength(1);
});

test('adds a value of unknown type to a text', async ({screen}) => {
  const api = await openApi();
  const [article] = await api.findArticles('Silla');
  await expect(screen.getByText('Artículo ' + article.attributes?.name)).toBeHidden();
});

test('gives a null where the data also takes nothing', async () => {
  const api = await openApi();
  await api.moveOrder('1', null);
});

test('says that a null is a text', async () => {
  const api = await openApi();
  const {note} = await api.storedOrder('1');
  await api.noteOrder('1', note!);
});

test('says that a null is a value left out', async () => {
  const api = await openApi();
  const {note} = await api.storedOrder('1');
  const paidBy = note as string | undefined;
  await api.createOrder({articleId: '1', paidBy});
});

test('looks in a list from a position', async () => {
  expect(['Silla', 'Mesa'].includes('Silla', 1)).toBe(false);
});

test('asks two functions of the same name for the same', async () => {
  const bar = await openBar();
  expect(await bar.countIn('Barra')).toBe(1);
});
