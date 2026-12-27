import type {App, Locator, Screen} from 'e2e';
export interface Device {
  locator(selector: string): Locator;
  installApp(): Promise<void>;
  openLink(url: string): Promise<void>;
  dismissKeyboard(): Promise<void>;
  setPermission(name: string, value: 'grant' | 'deny'): Promise<void>;
  setAirplaneMode(on: boolean): Promise<void>;
}
type Fixtures = {app: App; device: Device; screen: Screen; platform: string};
type Body = (fixtures: Fixtures) => Promise<void>;
export interface TestCase {
  readonly registered: true;
}
export interface TestAPI {
  (title: string, body: Body): TestCase;
  (title: string, options: {tags?: string[]; platforms?: readonly string[]; skip?: boolean | string}, body: Body): TestCase;
  skip(condition: boolean, reason?: string): void;
  beforeAll(hook: () => Promise<void>): void;
  beforeEach(hook: Body): void;
  afterEach(hook: Body): void;
  only(title: string, body: Body): TestCase;
  skip(title: string, body: Body): TestCase;
  extend(): TestAPI;
  extend(fixtures: Record<string, (fixtures: Fixtures, use: (value: string) => Promise<void>) => Promise<void>>): TestAPI;
}
export const test: TestAPI;
export const describe: {
  (title: string, body: () => void): void;
  (title: string, options: {serial?: boolean}, body: () => void): void;
};
