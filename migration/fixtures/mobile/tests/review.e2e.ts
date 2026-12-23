// What has no equivalent: each test stays in review, with the line that stops it.
import {describe, test} from '@e2e-dev/mobile';
import {expect} from 'e2e';
import {readStock} from './support/api.ts';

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
