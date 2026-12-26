import { expect, test } from '@playwright/test';
import { open } from './utils';

test('copy puts the install command on the clipboard without the prompt', async ({ page }) => {
  // Keep the developer's system clipboard intact.
  await page.addInitScript(() => {
    navigator.clipboard.writeText = async (text) => { document.body.dataset.copied = text; };
  });
  await open(page);
  await page.getByRole('button', { name: /copy the install command/i }).click();
  await expect(page.locator('#install [role=status]')).toHaveText('Copied!');
  await expect(page.locator('body')).toHaveAttribute('data-copied', 'cargo install cargo-q --locked');
});

test('copy selects the command for manual copying if the browser refuses', async ({ page }) => {
  await page.addInitScript(() => {
    navigator.clipboard.writeText = async () => { throw new Error('Permission denied'); };
  });
  await open(page);
  await page.locator('#install button').click();
  await expect(page.locator('#install [role=status]')).toContainText('manually');
  expect(await page.evaluate(() => window.getSelection()?.toString())).toBe('cargo install cargo-q --locked');
});

test('a parser failure leaves the instructions and plans available', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/cargo-q.wasm', route => route.abort());
  await page.goto('/');
  await expect(page.getByRole('alert')).toContainText('parser could not load');
  await expect(page.locator('#install button')).toBeEnabled();
  await expect(page.locator('[data-run]').first()).toBeDisabled();
  await page.locator('#flags summary').first().click();
  await expect(page.locator('#flags pre').first()).toContainText('cargo test');
  await page.unroute('**/cargo-q.wasm');
  await page.getByRole('button', { name: 'Reload the page' }).click();
  await expect(page.locator('[data-run]').first()).toBeEnabled();
  expect(errors).toEqual([]);
});

test('Escape leaves the terminal for the first example', async ({ page }) => {
  await open(page);
  await page.locator('#terminal').click();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: /Run in order/ })).toBeFocused();
});

test.describe('on a touch screen', () => {
  test.use({ viewport: { width: 360, height: 800 }, hasTouch: true, isMobile: true, contextOptions: { reducedMotion: 'reduce' } });

  test('a flag shows its plan and runs without a hover or opening the keyboard', async ({ page }) => {
    await open(page);
    const card = page.locator('#flags article').filter({ hasText: '--parallel' });
    await card.locator('summary').tap();
    await expect(card.locator('pre')).toContainText('cargo check');
    await card.getByRole('button').tap();
    await expect(page.locator('#split .pill-command')).toHaveCount(3);
    await expect(page.locator('#terminal textarea')).not.toBeFocused();
    await expect(page.locator('#terminal')).toBeInViewport();
  });

  test('Stop interrupts watch without a physical keyboard', async ({ page }) => {
    await open(page);
    await page.locator('[data-run="cargo q watch"]').tap();
    const stop = page.getByRole('button', { name: 'Stop', exact: true });
    await expect(stop).toBeEnabled();
    await stop.tap();
    await expect(page.locator('#exit-code')).toHaveText('130');
    await expect(stop).toBeDisabled();
  });
});
