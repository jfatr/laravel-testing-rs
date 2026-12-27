// Groups, their hooks and the names that would be the same in Rust.
import {describe, test} from '@e2e-dev/mobile';
import {expect, type Screen} from 'e2e';
import {openApi} from './support/api.ts';
import type {Direction, Option} from './support/types.ts';
import {type Fixtures, endEditing} from './support/steps.ts';

const signOut = async ({screen}: Fixtures) => {
  const exit = screen.getByText('Salir');
  if (!(await exit.isVisible())) return;
  await exit.tap();
};

const options = {tags: ['smoke']};
const opens = async ({screen}: Fixtures) => {
  await screen.getByText('Abrir').tap();
};

/** The same name as a test. */
async function itPays(screen: Screen, way: Option): Promise<Direction> {
  await screen.getByText(way.label).tap();
  return {street: way.label, floor: null};
}

describe('with a session', () => {
  test.afterEach(signOut);

  test('opens', {...options, platforms: ['ios']}, opens);

  test('pays', async ({screen}) => {
    expect(await itPays(screen, {label: 'Efectivo'})).toEqual({street: 'Efectivo', floor: null});
  });
});

describe('without one', () => {
  test('pays', async ({screen}) => {
    await screen.getByText('Pagar').tap();
  });
  test('pays 2', async () => {
    const api = await openApi();
    await api.open('Mesa');
  });
});

describe('an order in two steps', {serial : false}, () => {
  test('is alone', async ({screen}) => {
    await screen.getByText('Pedir').tap();
  });
});

test('pays', async ({screen}) => {
  await screen.getByText('Uno').tap();
});
test('pays', async ({screen}) => {
  await screen.getByText('Dos').tap();
});
test('pays 2', async ({screen}) => {
  await screen.getByText('Tres').tap();
});

const TAPS = ['uno', 'dos', 'tres'];
const PAIRS = [['uno', 'dos'], ['tres']];
const PASSES = 3;

describe('an arrow', () => test('gives its only test', async ({screen}) => {
  await screen.getByText('Uno').tap();
}));

test('counts', async ({screen}) => {
  const rows = screen.getByTestId('row');
  for (let index = 0; index < 3; index++) await rows.nth(index).tap();
  const tries = 3;
  for (let index = 1; index <= tries; index++) await rows.nth(index).tap();
  for (let pass = 0; pass < PASSES / 2; pass++) await rows.first().tap();
  for (let index = 0; index <= TAPS.length - 1; index++) await screen.getByText(TAPS[index]).tap();
  const count = await rows.count();
  await expect(rows).toHaveCount(count);
  await expect(rows).toHaveCount(count + 1);
  const texts = await rows.allTextContents();
  const length = texts.length;
  expect(TAPS).toHaveLength(length);
  expect(length).toBe(TAPS.length);
});

test('looks for a position', async ({device, platform, screen}) => {
  const rows = screen.getByTestId('row');
  expect(TAPS[TAPS.indexOf('uno')]).toBeDefined();
  await screen.getByText(TAPS[TAPS.indexOf('dos')]).tap();
  const count = await rows.count();
  if (TAPS[count - 1]) await rows.nth(count - 1).tap();
  if (TAPS[0.5]) await rows.first().tap();
  const texts = await rows.allTextContents();
  const label = texts[0] || await rows.first().inputValue();
  const [first, second] = texts;
  await screen.getByText(texts[0] ?? texts[1] ?? label).tap();
  await screen.getByText(first ?? second ?? 'none').tap();
  await screen.getByText((count > 3 ? texts[0] : texts[1]) ?? 'none').tap();
  for (const tap of names()) await screen.getByText(tap).tap();
  expect(sizes()).toHaveLength(2);
  await screen.getByText(twice('uno')).tap();
  const {device: phone, platform: target} = {device, platform};
  if (target === 'ios') await phone.dismissKeyboard();
});

function names(): string[] {
  const written = ['uno', 'dos'];
  return written;
}
function sizes(): number[] {
  const written = [1, 2];
  return written;
}
function twice(text: string): string;
function twice(text: string, times: number): string;
function twice(text: string, times = 2): string {
  return text.repeat(times);
}

test('copies lists of texts', async ({screen}) => {
  const copy = TAPS.slice();
  copy.push('cuatro');
  const local = ['a', 'b'];
  const some = local.slice(0, 1);
  some.push('c');
  const rest = TAPS.slice(-copy.length);
  const chosen = await screen.getByTestId('row').isVisible() ? ['a'] : ['b', 'c'];
  for (const tap of TAPS.slice().reverse()) await screen.getByText(tap).tap();
  for (const pair of PAIRS) await screen.getByText(pair[0]).tap();
  expect(TAPS).toContain('uno');
  expect(chosen).toContain(rest[0] ?? 'a');
});

test('goes over lists', async ({device, platform, screen}) => {
  const taps = ['uno'];
  taps.push('dos', 'tres');
  taps.reverse();
  const last = taps.slice().reverse();
  const [, second] = last;
  for (const [, tap] of taps.entries()) await screen.getByText(tap).tap();
  expect(last).toHaveLength(taps.length);
  if (second === 'dos') await screen.getByText(second).tap();
  else if (process.env.ONLY_HERE === 'yes') await screen.getByText('Nunca').tap();
  else await screen.getByText('Otro').tap();
  await endEditing({device, platform});
});

test('calls its variables as the translation does', async ({screen}) => {
  const texts = await screen.getByTestId('row').allTextContents();
  for (const one of ['uno', 'dos']) expect(texts).toContain(one);
  const [name] = texts;
  const text = 'Mesa';
  await screen.getByText((name ?? '') || text).tap();
  const one = 'uno';
  expect(texts.includes(one)).toBe(true);
  expect(texts.indexOf(one)).toBe(0);
  const value = '3';
  await expect.poll(() => screen.getByTestId('total').inputValue()).toBe(value);
  const map = 'plano';
  seen.set('a', map);
  expect(seen.get(map) ?? 'none').toBe('none');
  const nameText = 'nombre';
  const {name: taken, text: other} = {name: one, text};
  await screen.getByText(`${nameText} ${taken} ${other}`).tap();
});

const seen = new Map<string, string>();

test('says in a text what looks like code', async ({screen}) => {
  const states = ['order.awaiting_payment'];
  expect(states.includes('order.awaiting_payment')).toBe(true);
  const order = {id: '1', awaitingPayment: 'order.awaiting_payment'};
  expect(states.includes(order.awaitingPayment)).toBe(true);
  for (let i = 0; i < 2; i++) await screen.getByText('i').tap();
});

test('looks for quotes, and then goes over rows', async ({screen}) => {
  const rows = screen.getByTestId('row');
  for (let i = 0; i < 2; i++) {
    const said = (await screen.getByTestId('total').inputValue()).replace(/"/g, '');
    await rows.nth(i).tap();
    await screen.getByText(said).tap();
  }
});

test('takes what is between quotes', async ({screen}) => {
  const name = /"([^"]+)"/.exec('una "Mesa"')?.[1] ?? 'ninguna';
  await screen.getByText(name).tap();
});
