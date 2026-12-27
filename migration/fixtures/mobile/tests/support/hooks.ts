import {test} from '@e2e-dev/mobile';

/** Each file that loads this one starts so. */
test.beforeEach(async ({app}) => {
  await app.restart();
});
