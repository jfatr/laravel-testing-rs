// Tests made by something that the translator doesn't follow: each one is counted, and in review.
import {describe, test} from '@e2e-dev/mobile';
import {type Fixtures} from './support/steps.ts';

const opens = async ({screen}: Fixtures) => {
  await screen.getByText('Mesa').tap();
};

const makeTest = (role: string) => test.extend({role: async (_, use) => use(role)});
const adminTest = makeTest('admin');
describe('of a role', () => {
  adminTest('is made by a function', opens);
});

let its = test.extend({customer: async (_, use) => use('Ana')});
describe('of a variable', () => {
  its('may change', opens);
});

const tests = {authed: makeTest('user')};
describe('of an object', () => {
  tests.authed('is a field', opens);
});

const createSuite = () => ({test: makeTest('guest')});
const {test: guestTest} = createSuite();
describe('of a suite', () => {
  guestTest('is taken apart', opens);
});

const args = ['is given in a list', opens] as const;
describe('skipped', () => {
  test.skip(...args);
});

const {skip} = makeTest('nobody');
describe('of a test taken apart', () => {
  skip('is only this', opens);
});

const namedTest = Object.assign(makeTest('named'), {role: 'named'});
describe('of a test with something else', () => {
  namedTest('is not of the type of a test', opens);
});

type It = (title: string, body: typeof opens) => unknown;
const as = (role: string): It => makeTest(role);
describe('of another type', () => {
  as('typed')('is made and called', opens);
});

test('is beside them', opens);
