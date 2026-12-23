import {test} from '@e2e-dev/mobile';
import {openApi} from './support/api.ts';

test.afterEach(async () => {
  const api = await openApi();
  await api.remove('articles', '1');
});

test('opens what an earlier file made and the project makes again', async ({screen}) => {
  await screen.getByText('Mesa').tap();
});
