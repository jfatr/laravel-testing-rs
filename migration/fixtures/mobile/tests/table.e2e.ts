// Each equivalence between `e2e` and `Mobile`, once.
import {test} from '@e2e-dev/mobile';
import {expect} from 'e2e';
import 'untyped-lib';
import {endEditing, methodLabel, signIn, suffix} from './support/steps.ts';

/** Worked out once, so both uses are the same customer. */
const CUSTOMER = {name: `Cliente ${suffix()}`, city: 'Vigo'};

test('finds', async ({device, screen}) => {
  await screen.getByTestId('id').tap();
  await screen.getByText('Guardar', {visible: true}).tap();
  await screen.getByText(/^\d+,\d{2} €$/i).tap();
  await screen.getByLabel('Cerrar').tap();
  await screen.getByPlaceholder('Buscar').tap();
  await screen.getByDisplayValue('ana@example.test').tap();
  await screen.getByRole('button', {name: 'Volver'}).tap();
  await screen.getByRole('switch').tap();
  await device.locator('role=ScrollView').getByText('Fila').first().tap();
  await screen.getByTestId('row').filter({hasText: /curso/i}).last().tap();
  await screen.getByTestId('row').filter({hasText: 'Mesa'}).first().tap();
  await screen.getByTestId('row').filter({hasText: CUSTOMER.name}).first().tap();
  await screen.getByTestId('row').nth(2).tap();
});

test('acts', {tags: ['smoke']}, async ({app, device, screen, platform}) => {
  await signIn({app, device, screen, platform});
  const field = screen.getByTestId('name');
  await field.clear();
  await field.fill(`E2E ${suffix(4)}`, {timeout: 10_000});
  await field.pressSequentially('12,50');
  await field.press('Enter');
  await endEditing({device, platform}, field);
  await field.tap({timeout: 1_500});
  await field.tap({position: {x: 4, y: 8.5}});
  await field.tap({position: {x: 4, y: 8.5}, timeout: 2_000});
  await field.swipe({direction: 'left'});
  await field.swipe({direction: 'down', momentum: 'slow'});
  await screen.tapAt({x: 10, y: 20});
  await screen.swipe({from: {x: 2, y: 420}, to: {x: 320, y: 420}});
  await screen.swipe({direction: 'up'});
  await screen.swipe({direction: 'down', momentum: 'fast'});
  await screen.scrollUntilVisible(field, {timeout: 15_000, direction: 'up'});
  await screen.scrollUntilVisible(field);
  await device.dismissKeyboard();
  await device.openLink('shop:///orders');
  await device.setPermission('location', 'deny');
  await app.restart();
  await app.back();
});

const PHONES = ['ios', 'android'] as const;

test('knows its platform', {platforms: PHONES}, async ({device, screen, platform}) => {
  if (platform === 'ios') await screen.getByRole('button', {name: 'Confirm'}).tap();
  else await device.locator('id=android:id/button1').tap();
  await expect(screen.getByText(platform === 'android' ? 'Atrás' : 'Volver')).toBeVisible();
  await expect(screen.getByText(`Desde ${platform}`)).toBeVisible();
});

test('reads what iOS says', async ({screen, platform}) => {
  test.skip(platform !== 'ios', 'only iOS joins the labels of a card');
  await screen.getByLabel('Silla, 12,50 €').tap();
});

test('asserts', async ({screen}) => {
  const row = screen.getByTestId('row');
  await expect(row).toBeVisible();
  await expect(row).toBeVisible({timeout: 20_000});
  await expect(row).toBeHidden();
  await expect(row).not.toBeVisible();
  await expect(row).toBeEnabled();
  await expect(row).toBeDisabled();
  await expect(row).toBeSelected();
  await expect(row).toHaveCount(0);
  await expect(row).toHaveText('Efectivo');
  await expect(row).toHaveValue(/^\d+$/);
  await expect(row).toContainText(methodLabel('card'));
  await expect(row).not.toContainText('Error');
});

test('keeps the name it made', async ({screen}) => {
  await screen.getByTestId('name').fill(CUSTOMER.name);
  await expect(screen.getByText(CUSTOMER.name)).toBeVisible();
});

test('reads', async ({screen}) => {
  const row = screen.getByTestId('row');
  const text = (await row.textContent()) ?? '';
  expect(text.trim().toLowerCase()).toBe('efectivo');
  expect(text).toMatch(/^\d{2}\/\d{2}$/);
  expect(await row.inputValue(), `the value of ${text}`).not.toBe('');
  expect(await row.allTextContents()).toHaveLength(2);
  expect(await row.count()).toBeGreaterThan(1);
  if (await row.isVisible()) await row.tap();
  const box = await row.boundingBox();
  if (!box) throw new Error('no box');
  await screen.tapAt({x: box.x + box.width / 2, y: box.y - 4});
  await expect.poll(() => row.count(), {timeout: 10_000, interval: 250, message: 'the rows'}).toBe(3);
  await expect.poll(async () => (await row.textContent()) ?? '').toBe(text);
});

test('tries', async ({screen}) => {
  const row = screen.getByTestId('row');
  const save = screen.getByText('Guardar');
  for (let attempt = 0; attempt < 3 && (await save.isVisible()); attempt++) {
    await save.tap();
    try {
      await expect(row).toBeVisible({timeout: 5_000});
      break;
    } catch {
      // Once more.
    }
  }
  const missing = await row.textContent().catch(() => null);
  if (missing) await row.tap();
  await save.tap().catch(() => {});
  try {
    await row.tap();
  } finally {
    await save.tap();
  }
});

test('waits for the bank', {skip: 'the bank has no test card'}, async ({screen}) => {
  await screen.getByText('Pagar').tap();
});

const SALES = [
  {title: 'en efectivo', taps: ['Efectivo']},
  {title: 'con tarjeta', taps: ['Efectivo', 'Tarjeta'], paid: true, platforms: ['ios']}
];

for (const sale of SALES) {
  test(`cobra ${sale.title}`, {platforms: sale.platforms}, async ({screen}) => {
    for (const option of sale.taps) await screen.getByText(option).tap();
    if (sale.paid) await expect(screen.getByText('Pagado')).toBeVisible();
  });
}
