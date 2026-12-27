import { readFile } from 'node:fs/promises';

import { expect, test, type Page } from '@playwright/test';

async function pixel(page: Page, column: number, row: number) {
  return page.getByLabel('Canvas').evaluate(
    (canvas: HTMLCanvasElement, [x, y]) => {
      const context = canvas.getContext('2d');
      if (!context) throw new Error('Canvas unavailable');
      return [...context.getImageData(x, y, 1, 1).data];
    },
    [column, row],
  );
}

test('REQ-026 loads the editor and its assets from the deployment directory', async ({ page, baseURL }) => {
  const requests: string[] = [];
  page.on('request', (request) => requests.push(request.url()));
  page.on('websocket', (socket) => requests.push(socket.url()));
  await page.goto('./');
  await expect(page.getByLabel('Canvas')).toBeVisible();
  expect(requests.filter((url) => !url.startsWith(String(baseURL)))).toEqual([]);
  expect(requests.some((url) => url.endsWith('.wasm'))).toBe(true);
});

test('REQ-008, REQ-011 and REQ-026 restore a saved stroke on reload, at index.html and at a deep URL', async ({
  page,
  baseURL,
}) => {
  await page.goto('./');
  await page.getByLabel('Canvas').click({ position: { x: 16 * 2 + 8, y: 16 * 3 + 8 } });
  await expect(page.getByRole('status')).toHaveText('Saved · revision 1');
  await page.reload();
  expect(await pixel(page, 2, 3)).toEqual([24, 24, 24, 255]);
  await page.goto('index.html');
  expect(await pixel(page, 2, 3)).toEqual([24, 24, 24, 255]);
  const deepUrl = new URL('images/a&b?x=1&y=2#z', baseURL).href;
  const statuses: number[] = [];
  page.on('response', (response) => {
    if (response.request().isNavigationRequest()) statuses.push(response.status());
  });
  await page.goto(deepUrl);
  await expect.poll(() => statuses).toEqual([404, 200]);
  expect(await pixel(page, 2, 3)).toEqual([24, 24, 24, 255]);
  expect(page.url()).toBe(deepUrl);
});

test('REQ-024 and REQ-007 export the imported PNG pixels at their original dimensions', async ({ page }) => {
  await page.goto('./');
  const rgba = [255, 0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 128];
  const png = await page.evaluate(async (data) => {
    const canvas = new OffscreenCanvas(3, 1);
    const context = canvas.getContext('2d');
    if (!context) throw new Error('Canvas unavailable');
    context.putImageData(new ImageData(new Uint8ClampedArray(data), 3), 0, 0);
    return [...new Uint8Array(await (await canvas.convertToBlob()).arrayBuffer())];
  }, rgba);
  const chooser = page.waitForEvent('filechooser');
  await page.getByRole('button', { name: 'Import PNG' }).click();
  await (await chooser).setFiles({ name: 'sprite.png', mimeType: 'image/png', buffer: Buffer.from(png) });
  await page.getByRole('button', { name: 'Replace' }).click();
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export PNG' }).click();
  const file = await readFile(await (await download).path());
  const result = await page.evaluate(
    async (bytes) => {
      const image = await createImageBitmap(new Blob([new Uint8Array(bytes)], { type: 'image/png' }));
      const { width, height } = image;
      const context = new OffscreenCanvas(width, height).getContext('2d');
      if (!context) throw new Error('Canvas unavailable');
      context.drawImage(image, 0, 0);
      return { width, height, rgba: [...context.getImageData(0, 0, width, height).data] };
    },
    [...file],
  );
  expect(result).toEqual({ width: 3, height: 1, rgba });
});

test('REQ-009 draws at the intended image coordinate after zooming', async ({ page }) => {
  await page.goto('./');
  await expect(page.getByLabel('Zoom')).toHaveText('16×');
  await page.keyboard.press('-');
  await expect(page.getByLabel('Zoom')).toHaveText('12×');
  await page.getByLabel('Canvas').click({ position: { x: 12 * 9 + 6, y: 12 * 19 + 6 } });
  expect(await pixel(page, 9, 19)).toEqual([24, 24, 24, 255]);
});
