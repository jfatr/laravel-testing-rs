// Ways to register a test that the translator doesn't know: none is left out in silence.
import {describe, test} from '@e2e-dev/mobile';
import {type Fixtures} from './support/steps.ts';

const opens = async ({screen}: Fixtures) => {
  await screen.getByText('Mesa').tap();
};

describe('a group', () => {
  test.skip('has only this', opens);
});

const TITLES = ['uno', 'dos'];
describe('made one by one', () => TITLES.forEach((title) => test(title, opens)));

describe('skipped one by one', () => {
  for (const title of TITLES) test.skip(title, opens);
});
describe('skipped by an arrow', () => TITLES.forEach((title) => test.skip(title, opens)));

const its = test.extend({customer: async (_, use) => use('Ana')});
its.beforeEach(opens);
its('has a fixture of its own', opens);

export default test('is what the file gives', opens);

test('is beside them', opens);
