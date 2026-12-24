import {request} from 'node:https';

type Resource = {id: string; attributes?: Record<string, unknown>};
export type Order = {status: string; lines: number; note: string | null};

const send = async (path: string): Promise<any> => request(`https://backend.test${path}`).end();

/** Makes and reads data over HTTP. In Rust the project answers each method. */
export async function openApi() {
  return {
    createArticle: async (name: string, price: number, tagIds: string[] = []): Promise<string> => send(`/articles/${name}/${price}/${tagIds}`),
    createOrder: async (options: {articleId: string; paidBy?: string}): Promise<{id: string; orderNumber: string}> => send(options.articleId),
    findArticles: async (search: string, withTrashed = false): Promise<Resource[]> => send(`/articles?${search}&${withTrashed}`),
    storedOrder: async (id: string): Promise<Order> => send(`/orders/${id}`),
    refundOf: async (id: string): Promise<{number: string; total: number} | null> => send(`/refunds/${id}`),
    hasOrdersIn: async (year: number): Promise<boolean> => send(`/orders?${year}`),
    noteOrder: async (id: string, note: string | null = 'draft'): Promise<void> => send(`/orders/${id}/${note}`),
    tagOrder: async (id: string, tag: string | null): Promise<void> => send(`/orders/${id}/tags/${tag}`),
    moveOrder: async (id: string, place: string | null | undefined): Promise<void> => send(`/orders/${id}/places/${place}`),
    open: async (name: string): Promise<void> => send(`/open/${name}`),
    remove: async (type: string, id: string): Promise<void> => send(`/${type}/${id}`),
    close: async (till?: string): Promise<void> => (till ? send(`/tills/${till}`) : undefined)
  };
}

/** Another client, of one of the accounts. */
export async function openStock(account = 'main') {
  return {
    countIn: async (place: string): Promise<number> => send(`/${account}/stock/${place}`),
    findArticles: async (search: string): Promise<Resource[]> => send(`/${account}/stock?${search}`)
  };
}

/** What the shop has to send, which it also cancels. */
export async function cancelShipments(): Promise<{status: string; branch: string | null}[]> {
  return send('/shipments');
}

/** Not in the profile: it stays in review. */
export async function readStock(): Promise<number> {
  return send('/stock');
}
