import {request} from 'node:https';

const send = async (path: string): Promise<any> => request(`https://bar.test${path}`).end();

/** It has the name of the one of api.ts, and asks another. */
export async function openStock() {
  return {
    countIn: async (place: string): Promise<number> => send(`/stock/${place}`)
  };
}
