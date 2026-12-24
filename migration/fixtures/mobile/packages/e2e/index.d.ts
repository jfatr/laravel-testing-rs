// The part of `e2e` the fixtures use, with its shapes and none of its code.
type Text = string | RegExp;
type Timeout = {timeout?: number};
type Point = {x: number; y: number};
type Side = 'up' | 'down' | 'left' | 'right';
type Momentum = 'none' | 'slow' | 'fast';
export interface Queries {
  getByTestId(id: Text): Locator;
  getByText(text: Text, options?: {visible?: boolean}): Locator;
  getByLabel(label: Text): Locator;
  getByPlaceholder(text: Text): Locator;
  getByDisplayValue(value: Text): Locator;
  getByRole(role: string, options?: {name?: Text}): Locator;
}
export interface Locator extends Queries {
  first(): Locator;
  last(): Locator;
  nth(index: number): Locator;
  filter(options: {hasText?: Text}): Locator;
  tap(options?: Timeout & {position?: Point}): Promise<void>;
  fill(text: string, options?: Timeout): Promise<void>;
  clear(options?: Timeout): Promise<void>;
  pressSequentially(text: string): Promise<void>;
  press(key: string): Promise<void>;
  swipe(options: Timeout & {direction: Side; momentum?: Momentum}): Promise<void>;
  textContent(): Promise<string | null>;
  inputValue(): Promise<string>;
  allTextContents(): Promise<string[]>;
  isVisible(): Promise<boolean>;
  count(): Promise<number>;
  boundingBox(): Promise<{x: number; y: number; width: number; height: number} | null>;
}
export interface Screen extends Queries {
  tapAt(point: Point): Promise<void>;
  swipe(options: {from: Point; to: Point} | {direction: Side; momentum?: Momentum}): Promise<void>;
  scrollUntilVisible(locator: Locator, options?: Timeout & {direction?: Side; momentum?: Momentum}): Promise<void>;
}
export interface App {
  open(): Promise<void>;
  restart(): Promise<void>;
  back(): Promise<void>;
}
interface Matchers {
  not: Matchers;
  toBeVisible(options?: Timeout): Promise<void>;
  toBeHidden(options?: Timeout): Promise<void>;
  toBeEnabled(options?: Timeout): Promise<void>;
  toBeDisabled(options?: Timeout): Promise<void>;
  toBeSelected(options?: Timeout): Promise<void>;
  toHaveCount(count: number, options?: Timeout): Promise<void>;
  toHaveText(text: Text, options?: Timeout): Promise<void>;
  toHaveValue(text: Text, options?: Timeout): Promise<void>;
  toContainText(text: Text, options?: Timeout): Promise<void>;
}
interface Values {
  not: Values;
  toBe(value: unknown): void;
  toEqual(value: unknown): void;
  toMatchObject(value: object): void;
  toMatch(pattern: RegExp): void;
  toContain(value: unknown): void;
  toHaveLength(length: number): void;
  toBeGreaterThan(value: number): void;
  toBeDefined(): void;
  toBeNull(): void;
}
interface Polled {
  not: Polled;
  toBe(value: unknown): Promise<void>;
  toEqual(value: unknown): Promise<void>;
  toBeDefined(): Promise<void>;
  toBeNull(): Promise<void>;
  toMatchObject(value: object): Promise<void>;
  toBeGreaterThan(value: number): Promise<void>;
}
export const expect: {
  (locator: Locator): Matchers;
  (value: string | number | boolean | object | null | undefined, message?: string): Values;
  poll(read: () => unknown, options?: Timeout & {interval?: number; message?: string}): Polled;
};
export interface Secret extends String {}
export interface Credential {
  username: string;
  password: string;
}
export const credentials: {user(name: string): Credential};
