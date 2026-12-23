// What a test makes and reads without the app.
import {test} from '@e2e-dev/mobile';
import {expect} from 'e2e';
import {cancelShipments, openApi} from './support/api.ts';

test('makes its data and reads what the app stored', async ({screen}) => {
  const api = await openApi();
  let articleId = '';
  const created: [string, string][] = [];
  try {
    articleId = await api.createArticle('Silla', 12.5);
    const {id, orderNumber} = await api.createOrder({articleId, paidBy: 'card'});
    created.push(['orders', id]);
    await screen.getByText(orderNumber).tap();
    await screen.getByText('Reembolsar').tap();

    expect(await api.storedOrder(id)).toEqual({status: 'refunded', lines: 1, note: null});
    const refund = await api.refundOf(id);
    expect(refund).toMatchObject({total: 12.5});
    await screen.getByText(refund?.number ?? '').tap();
    await expect.poll(() => api.hasOrdersIn(2026), {timeout: 20_000, interval: 1_000}).toBe(false);
  } finally {
    for (const [type, id] of created.reverse()) await api.remove(type, id).catch(() => {});
    if (articleId) await api.remove('articles', articleId);
    await api.close();
  }
});

test('reads fields of unknown type', async ({screen}) => {
  const api = await openApi();
  await screen.getByText('Borrar').tap();
  const names = (await api.findArticles('Silla', true))
    .filter((article) => Number(article.attributes?.price) === 12.5)
    .map((article) => String(article.attributes?.name ?? ''));
  expect(names).toEqual([]);
  const any = await api.hasOrdersIn(2026).finally(() => api.close());
  expect(any).toBe(true);
});

test('cancels what it sent', async ({screen}) => {
  try {
    await screen.getByText('Enviar').tap();
    expect(await cancelShipments()).toContain({status: 'sent', branch: 'new'});
  } finally {
    await cancelShipments();
  }
});

test('goes on after it removes something', async ({screen}) => {
  const api = await openApi();
  const id = await api.createArticle('Banco', 3);
  try {
    await screen.getByText('Banco').tap();
  } finally {
    await api.remove('articles', id);
  }
  await screen.getByText('Sin artículos').tap();
});
