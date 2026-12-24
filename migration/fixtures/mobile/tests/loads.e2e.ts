// A file that takes hooks from another one only by loading it.
import {test} from '@e2e-dev/mobile';
import './support/hooks.ts';

test('runs after a hook of another file', async ({screen}) => {
  await screen.getByText('Mesa').tap();
});
