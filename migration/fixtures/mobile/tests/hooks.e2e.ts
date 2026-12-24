// What a test and its hooks remove, when a later hook looks at what is left.
import {test} from '@e2e-dev/mobile';
import {expect} from 'e2e';
import {openApi} from './support/api.ts';

test.afterEach(async () => {
  const api = await openApi();
  await api.remove('articles', '1');
});

test.afterEach(async () => {
  const api = await openApi();
  expect(await api.findArticles('Mesa')).toHaveLength(0);
});

test.afterEach(async () => {
  const api = await openApi();
  await api.remove('articles', '2');
});

test('removes what it made', async ({screen}) => {
  const api = await openApi();
  const id = await api.createArticle('Mesa', 9);
  try {
    await screen.getByText('Mesa').tap();
  } finally {
    await api.remove('articles', id);
  }
});
