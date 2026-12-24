import type {Device} from '@e2e-dev/mobile';
import {type App, type Locator, type Screen, credentials, expect} from 'e2e';

export type Fixtures = {app: App; device: Device; screen: Screen; platform: string};
export const HOME_TIMEOUT = 60_000;
const NOT_NOW = /^(Ahora no|Not now)$/i;
const LABELS = {cash: 'Efectivo', card: 'Tarjeta'} as const;
const seen = new Map<string, string>();
let installed = false;

/** Two values and a default. */
export const suffix = (digits = 6): string => Date.now().toString().slice(-digits);

export const methodLabel = (method: keyof typeof LABELS): string => LABELS[method];

export const home = (screen: Screen) => screen.getByTestId('tab-home');

export async function firstVisible(locators: Locator[], timeout: number): Promise<number> {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    for (const [index, locator] of locators.entries()) {
      if (await locator.first().isVisible()) return index;
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  return -1;
}

/** A function that another helper waits on. */
export function submitted(screen: Screen): () => Promise<boolean> {
  const password = screen.getByTestId('password');
  return async () => !(await password.isVisible());
}

async function fillSecret(field: Locator, text: string, done: () => Promise<boolean> = async () => false) {
  for (let attempt = 0; attempt < 3; attempt++) {
    await field.fill(text);
    if (await done()) return true;
  }
  return false;
}

export async function endEditing({device, platform}: Pick<Fixtures, 'device' | 'platform'>, field?: Locator) {
  if (platform !== 'ios') return;
  try {
    await device.dismissKeyboard();
  } catch (error) {
    if (!field) throw error;
    await field.press('Enter');
  }
}

/** Signs in, and calls itself once when somebody else was. */
export async function signIn(fixtures: Fixtures, account = 'owner'): Promise<void> {
  const {app, device, platform, screen} = fixtures;
  if (!installed) {
    await device.installApp();
    installed = true;
  }
  await app.open();
  if (platform === 'android') await app.back();
  const start = screen.getByText('Inicio de sesión');
  const landed = await firstVisible([home(screen), start], HOME_TIMEOUT);
  if (landed === -1) throw new Error(`nothing opened for ${account}`);
  if (landed === 1) {
    await start.tap();
    const {username, password} = credentials.user(account);
    await screen.getByTestId('email').fill(username);
    await fillSecret(screen.getByTestId('password'), password, submitted(screen));
    const notNow = screen.getByText(NOT_NOW);
    if (await notNow.first().isVisible()) await notNow.first().tap();
    seen.set(account, username);
  }
  await expect(home(screen)).toBeVisible({timeout: HOME_TIMEOUT});
  if (seen.get(account) !== credentials.user(account).username) return signIn(fixtures, account);
}
