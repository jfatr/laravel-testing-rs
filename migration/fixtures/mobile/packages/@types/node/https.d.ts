declare module 'node:https' {
  export function request(url: string): {end(body?: string): void};
}
