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
export const test: {
  (title: string, body: Body): void;
  (title: string, options: {tags?: string[]; platforms?: readonly string[]; skip?: boolean | string}, body: Body): void;
  skip(condition: boolean, reason?: string): void;
  beforeAll(hook: () => Promise<void>): void;
  afterEach(hook: Body): void;
};
export function describe(title: string, options: {serial?: boolean}, body: () => void): void;
