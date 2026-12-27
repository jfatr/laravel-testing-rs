import {test} from '@e2e-dev/mobile';

test('opens what an earlier file made', async ({screen}) => {
  await screen.getByText('Silla').tap();
});
