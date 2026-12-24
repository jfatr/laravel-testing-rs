/** A package without types, which the suite describes. */
declare module 'untyped-lib' {
  export function parse(text: string): string;
  export const version: string;
}
