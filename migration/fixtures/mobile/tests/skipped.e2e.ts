// Tests of a group that is skipped, beside one that runs: the file is not complete.
import {describe, test} from '@e2e-dev/mobile';
import {expect} from 'e2e';
import {type Fixtures} from './support/steps.ts';

const opens = async ({screen}: Fixtures) => {
  await screen.getByText('Mesa').tap();
};
const it = test.extend();

describe('skipped', () => {
  for (const title of ['uno', 'dos']) test.skip(title, opens);
});

it('is another name for a test', opens);

it('has a 5" screen', async ({screen}) => {
  await expect.poll(() => screen.getByTestId('row').count(), {timeout: 1500}).toBe(2);
});
