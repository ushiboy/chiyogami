import { mkdir, readdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';

import { expect, test, type Page } from '@playwright/test';

import { type McpClient, startMcp, startResidentMcp } from './mcp';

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

async function chooseAsset(page: Page, item: string) {
  await page.getByRole('button', { name: 'Asset' }).click();
  await expect(page.getByRole('menuitem', { name: 'Add Image…' })).toBeFocused();
  await page.getByRole('menuitem', { name: item }).click();
}

async function chooseCardAction(page: Page, card: string, item: string) {
  await page.getByRole('button', { name: `${card} menu` }).click();
  await expect(page.getByRole('menuitem', { name: 'Rename…' })).toBeFocused();
  await page.getByRole('menuitem', { name: item }).click();
}

async function createProject(page: Page, name = 'Untitled') {
  await page.goto('./');
  await page.getByRole('button', { name: 'New…' }).click();
  if (name !== 'Untitled') await page.getByLabel('Name').fill(name);
  await page.getByRole('button', { name: 'Create' }).click();
  await expect(page.getByRole('button', { name: 'Add Image…' })).toBeVisible();
}

async function openImage(page: Page) {
  await createProject(page);
  await page.getByRole('button', { name: 'Add Image…' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Add image' }).click();
  await expect(page.getByLabel('Canvas')).toBeVisible();
}

async function connect(page: Page, mcp: McpClient) {
  await page.getByRole('button', { name: 'MCP' }).click();
  await page.getByRole('menuitem', { name: 'Connect…' }).click();
  await page.getByLabel('Connection code').fill((await mcp.call('connect_browser')).text);
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(page.getByText('MCP Connected')).toBeVisible();
}

async function savedPixels(page: Page) {
  const saved = await page.evaluate(
    () =>
      new Promise<string | undefined>((resolve, reject) => {
        const opening = indexedDB.open('chiyogami:/some/path');
        opening.addEventListener('error', () => reject(opening.error));
        opening.addEventListener('success', () => {
          const database = opening.result;
          const reading = database.transaction('projects').objectStore('projects').get('latest');
          reading.addEventListener('error', () => reject(reading.error));
          reading.addEventListener('success', () => {
            database.close();
            resolve(reading.result && new TextDecoder().decode(reading.result));
          });
        });
      }),
  );
  return saved && JSON.parse(saved).images[0].frames[0].cels[0].pixels;
}

test('REQ-001 starts on an empty screen, creates and renames a project via the Project menu, adds an image, and deletes the last image', async ({
  page,
}) => {
  await page.goto('./');
  await expect(page.getByRole('button', { name: 'New…' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Open…' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Asset' })).toBeDisabled();
  await expect(page.getByRole('dialog')).toHaveCount(0);

  await page.getByRole('button', { name: 'Project' }).click();
  await expect(page.getByRole('menuitem', { name: 'New…' })).toBeFocused();
  await expect(page.getByRole('menuitem', { name: 'Rename…' })).toBeDisabled();
  await expect(page.getByRole('menuitem', { name: 'Download' })).toBeDisabled();
  await page.getByRole('menuitem', { name: 'New…' }).click();
  await expect(page.getByLabel('Width')).toHaveCount(0);
  await page.getByLabel('Name').fill('Quest');
  await page.getByRole('button', { name: 'Create' }).click();
  await expect(page.getByRole('heading', { name: 'Quest' })).toBeVisible();
  await expect(page.getByText(/no assets yet/i)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Asset' })).toBeEnabled();

  await page.getByRole('button', { name: 'Project' }).click();
  await expect(page.getByRole('menuitem', { name: 'New…' })).toBeFocused();
  await expect(page.getByRole('menuitem', { name: 'Download' })).toBeEnabled();
  await page.getByRole('menuitem', { name: 'Rename…' }).click();
  await page.getByRole('textbox', { name: 'Name' }).fill('Odyssey');
  await page.getByRole('dialog').getByRole('button', { name: 'Rename' }).click();
  await expect(page.getByRole('heading', { name: 'Odyssey' })).toBeVisible();

  await page.getByRole('button', { name: 'Add Image…' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Add image' }).click();
  await expect(page.getByLabel('Canvas')).toBeVisible();

  await page.getByRole('button', { name: 'MCP' }).click();
  await expect(page.getByRole('menuitem', { name: 'Connect…' })).toBeFocused();
  await expect(page.getByRole('menuitem', { name: 'Disconnect' })).toBeDisabled();
  await page.getByRole('menuitem', { name: 'Connect…' }).click();
  await expect(page.getByRole('dialog', { name: 'Connect to MCP' })).toBeVisible();
  await expect(page.getByText(/read and edit this project while connected/)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'MCP' })).toBeFocused();

  await page.getByRole('link', { name: 'Odyssey' }).click();
  await chooseCardAction(page, 'Image 1', 'Delete…');
  await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click();
  await expect(page.getByText(/no assets yet/i)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Add Image…' })).toBeFocused();
});

test('REQ-026 loads the editor and its assets from the deployment directory', async ({ page, baseURL }) => {
  const requests: string[] = [];
  page.on('request', (request) => requests.push(request.url()));
  page.on('websocket', (socket) => requests.push(socket.url()));
  await openImage(page);
  expect(requests.filter((url) => !url.startsWith(String(baseURL)))).toEqual([]);
  expect(requests.some((url) => url.endsWith('.wasm'))).toBe(true);
});

test('REQ-026 serves the licenses of the software in the build beside it', async ({ request }) => {
  const licenses = await (await request.get('./THIRD_PARTY_LICENSES.txt')).text();

  for (const name of ['png', 'react', 'tailwindcss', 'Lucide icons,', 'Single Page Apps for GitHub Pages'])
    expect(licenses).toMatch(new RegExp(`^${name} `, 'mu'));
});

test('REQ-008, REQ-011 and REQ-026 restore a saved stroke on reload, at index.html and at a deep URL', async ({
  page,
}) => {
  await openImage(page);
  await page.getByLabel('Canvas').click({ position: { x: 12 * 2 + 6, y: 12 * 3 + 6 } });
  await expect.poll(() => savedPixels(page)).toBe('00'.repeat(3 * 32 + 2) + '01' + '00'.repeat(32 * 32 - 3 * 32 - 3));
  const deepUrl = page.url() + '?x=1&y=2#a&b';
  const statuses: number[] = [];
  page.on('response', (response) => {
    if (response.request().isNavigationRequest()) statuses.push(response.status());
  });
  await page.reload();
  await expect.poll(() => statuses).toEqual([404, 200]);
  expect(await pixel(page, 2, 3)).toEqual([24, 24, 24, 255]);
  await page.goto('about:blank');
  await page.goto(deepUrl);
  await expect.poll(() => statuses).toEqual([404, 200, 404, 200]);
  expect(await pixel(page, 2, 3)).toEqual([24, 24, 24, 255]);
  expect(page.url()).toBe(deepUrl);
  await page.goBack();
  expect(page.url()).toBe('about:blank');
  await page.goto('index.html');
  await page.getByRole('link', { name: / px · / }).click();
  expect(await pixel(page, 2, 3)).toEqual([24, 24, 24, 255]);
});

test('REQ-024 and REQ-007 export the imported PNG pixels at their original dimensions', async ({ page }) => {
  await createProject(page);
  const rgba = [255, 0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 128];
  const png = await page.evaluate(async (data) => {
    const canvas = new OffscreenCanvas(3, 1);
    const context = canvas.getContext('2d');
    if (!context) throw new Error('Canvas unavailable');
    context.putImageData(new ImageData(new Uint8ClampedArray(data), 3), 0, 0);
    return [...new Uint8Array(await (await canvas.convertToBlob()).arrayBuffer())];
  }, rgba);
  const chooser = page.waitForEvent('filechooser');
  await chooseAsset(page, 'Import PNG…');
  await (await chooser).setFiles({ name: 'sprite.png', mimeType: 'image/png', buffer: Buffer.from(png) });
  await page.getByRole('button', { name: 'Add to this project' }).click();
  await page.getByRole('link', { name: /^sprite/ }).click();
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Frames menu' }).click();
  await page.getByRole('menuitem', { name: 'Export PNG' }).click();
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

test('REQ-006, REQ-027 and REQ-033 keep the page of an image when a file is dropped there, and open the project file dropped on the management page', async ({
  page,
}, testInfo) => {
  await createProject(page, 'Dropped');
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Project' }).click();
  await page.getByRole('menuitem', { name: 'Download' }).click();
  const file = testInfo.outputPath('dropped.chiyogami.json');
  await (await download).saveAs(file);

  const client = await page.context().newCDPSession(page);
  const drag = (type: 'dragEnter' | 'dragOver' | 'drop') =>
    client.send('Input.dispatchDragEvent', {
      type,
      x: 640,
      y: 400,
      data: { items: [], files: [file], dragOperationsMask: 1 },
    });
  const overlay = page.getByText('Drop a project file to open it');

  await page.getByRole('button', { name: 'Add Image…' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Add image' }).click();
  await expect(page.getByLabel('Canvas')).toBeVisible();
  const address = page.url();
  await drag('dragEnter');
  await drag('dragOver');
  await expect(overlay).toHaveCount(0);
  await drag('drop');
  await expect(page.getByLabel('Canvas')).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(page.url()).toBe(address);

  await page.getByRole('link', { name: 'Dropped' }).click();
  await expect(page.getByText('1 image')).toBeVisible();
  await drag('dragEnter');
  await drag('dragOver');
  await expect(overlay).toBeVisible();
  await drag('drop');
  await expect(overlay).toHaveCount(0);
  await page.getByRole('button', { name: 'Replace' }).click();
  await expect(page.getByText(/no assets yet/i)).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Dropped' })).toBeVisible();
  expect(page.context().pages()).toEqual([page]);
});

test('REQ-009 draws at the intended image coordinate after zooming', async ({ page }) => {
  await openImage(page);
  await expect(page.getByLabel('Zoom', { exact: true })).toHaveText('12×');
  await page.keyboard.press('-');
  await expect(page.getByLabel('Zoom', { exact: true })).toHaveText('8×');
  await page.getByLabel('Canvas').click({ position: { x: 8 * 9 + 4, y: 8 * 19 + 4 } });
  expect(await pixel(page, 9, 19)).toEqual([24, 24, 24, 255]);
});

for (const rootFontPx of [16, 24]) {
  test(`REQ-004 shows the selection tools in the one row of tools without moving the image, 640 pixels wide with a root font of ${rootFontPx} pixels`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 640, height: 800 });
    await openImage(page);
    await page.addStyleTag({ content: `:root { font-size: ${rootFontPx}px }` });
    const tools = page.getByRole('group', { name: 'Tools', exact: true });
    const before = [await page.getByLabel('Canvas').boundingBox(), await tools.boundingBox()];
    await page.keyboard.press('Control+a');
    const buttons = await tools.getByRole('button').all();
    const boxes = await Promise.all(buttons.map((button) => button.boundingBox()));
    expect(boxes).toHaveLength(16);
    expect(new Set(boxes.map((box) => box?.y)).size).toBe(1);
    expect(Math.max(...boxes.map((box) => (box ? box.x + box.width : Infinity)))).toBeLessThanOrEqual(640);
    const [button, bar] = [boxes[0], await tools.boundingBox()];
    expect(button && bar && button.y + button.height <= bar.y + bar.height).toBe(true);
    expect([await page.getByLabel('Canvas').boundingBox(), bar]).toEqual(before);
  });
}

test('REQ-009 shows the zoom, the hint and the position in one line between the tools and the image, which stays in place', async ({
  page,
}) => {
  await page.setViewportSize({ width: 640, height: 800 });
  await openImage(page);
  const canvas = page.getByLabel('Canvas');
  const before = await canvas.boundingBox();
  await page.keyboard.press('Control+a');
  await page.getByRole('button', { name: 'Rotate' }).click();
  const hint = page.getByText('Enter to apply · Esc to cancel');
  const position = page.getByLabel('Pixel');
  await expect(hint).toBeVisible();
  await expect(position).toHaveText('');
  expect(await canvas.boundingBox()).toEqual(before);
  await canvas.hover();
  await expect(position).toHaveText('16, 16');
  expect(await canvas.boundingBox()).toEqual(before);
  const parts = [
    page.getByRole('button', { name: 'Zoom out' }),
    page.getByLabel('Zoom', { exact: true }),
    page.getByRole('button', { name: 'Zoom in' }),
    page.getByRole('button', { name: 'Reset' }),
    hint,
    position,
  ];
  const boxes = await Promise.all(parts.map((part) => part.boundingBox()));
  const [view, tools] = await Promise.all(
    [page.getByRole('region', { name: 'Viewport' }), page.getByRole('group', { name: 'Tools', exact: true })].map(
      (part) => part.boundingBox(),
    ),
  );
  let left = view?.x ?? Infinity;
  for (const box of boxes) {
    expect(box && tools && box.y >= tools.y + tools.height).toBe(true);
    expect(box && view && box.y + box.height <= view.y).toBe(true);
    expect(box?.x).toBeGreaterThanOrEqual(left);
    left = (box?.x ?? 0) + (box?.width ?? 0);
  }
  expect(left).toBeLessThanOrEqual((view?.x ?? 0) + (view?.width ?? 0));
  await page.mouse.move(0, 0);
  await expect(position).toHaveText('');
  expect(await canvas.boundingBox()).toEqual(before);
});

for (const [width, height] of [
  [640, 600],
  [1280, 800],
])
  test(`REQ-009 pans by the scrollbars and the wheel without moving the viewport, ${width} pixels wide`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    await openImage(page);
    const canvas = page.getByLabel('Canvas');
    const viewport = page.getByRole('region', { name: 'Viewport' });
    const [across, down] = ['Scroll horizontally', 'Scroll vertically'].map((name) =>
      page.getByRole('scrollbar', { name }),
    );
    const box = async (part: typeof canvas) => {
      const found = await part.boundingBox();
      if (!found) throw new Error('A part of the page is hidden');
      return found;
    };
    const view = await box(viewport);
    await expect(across.locator('*')).toHaveCount(0);
    for (let step = 0; step < 4; step++) await page.keyboard.press('+');
    await expect(across.locator('*')).toHaveCount(1);
    expect(await box(viewport)).toEqual(view);
    const [row, column] = [await box(across), await box(down)];
    const side = await box(page.getByRole('complementary'));
    const frames = await box(page.getByRole('region', { name: 'Frames' }));
    expect([row.x, row.y, row.width, row.height]).toEqual([view.x, view.y + view.height, view.width, 12]);
    expect([column.x, column.y, column.width, column.height]).toEqual([view.x + view.width, view.y, 12, view.height]);
    expect(column.x + column.width).toBeLessThanOrEqual(side.x);
    expect(row.y + row.height).toBeLessThanOrEqual(frames.y);

    await page.mouse.move(row.x + row.width / 2, row.y + 6);
    await page.mouse.down();
    await page.mouse.move(row.x + row.width + 200, row.y - 100, { steps: 3 });
    await expect
      .poll(async () => Math.round((await box(canvas)).x + (await box(canvas)).width - view.x))
      .toBe(Math.round(view.width));
    await page.mouse.up();
    await page.mouse.click(column.x + 6, column.y + 2);
    await expect.poll(async () => Math.round((await box(canvas)).y - view.y)).toBe(0);
    await expect(page.getByRole('button', { name: 'Undo' })).toBeDisabled();

    const before = await box(canvas);
    await page.mouse.move(view.x + 50, view.y + 50);
    await page.mouse.wheel(0, 40);
    await expect.poll(async () => (await box(canvas)).y).toBe(before.y - 40);
    await page.keyboard.down('Shift');
    await page.mouse.wheel(0, -30);
    await page.keyboard.up('Shift');
    await expect.poll(async () => (await box(canvas)).x).toBe(before.x + 30);
    expect((await box(canvas)).y).toBe(before.y - 40);
    await page.keyboard.press('0');
    await expect(across.locator('*')).toHaveCount(0);
  });

test('REQ-009 and REQ-011 show a problem below the zoom buttons', async ({ page }) => {
  await openImage(page);
  await page.evaluate(() => sessionStorage.setItem('chiyogami.bridgeCode:/some/path', '1-f00d'));
  await page.reload();
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('Could not connect');
  const [problem, controls] = await Promise.all(
    [alert, page.getByRole('group', { name: 'Zoom controls' })].map((part) => part.boundingBox()),
  );
  expect(problem && controls && problem.y > controls.y + controls.height).toBe(true);
  await page.getByRole('button', { name: 'Zoom out' }).click();
  await expect(page.getByLabel('Zoom', { exact: true })).toHaveText('8×');
});

test('REQ-017 and REQ-033 dismiss a refusal, which lets clicks through to the frames below it', async ({ page }) => {
  await openImage(page);
  const add = page.getByRole('button', { name: 'Add frame' });
  for (let count = 1; count < 16; count += 1) await add.click();
  await page.getByRole('button', { name: 'Locked — Layer 1' }).click();
  const remove = page.getByRole('button', { name: 'Delete frame' });
  await remove.click();
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('unlock it first');
  const box = await alert.boundingBox();
  if (!box) throw new Error('The refusal has no place');
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect(page.getByRole('button', { name: 'Frame 16', exact: true })).toHaveAttribute('aria-pressed', 'false');
  await remove.click();
  await expect(alert).toBeVisible();
  await page.getByRole('button', { name: 'Dismiss' }).click();
  await expect(alert).toHaveCount(0);
});

test('REQ-004 keeps the floating pixels while Enter is held on a zoom button that reaches its limit', async ({
  page,
}) => {
  await openImage(page);
  await page.keyboard.press('Control+a');
  await page.getByRole('button', { name: 'Rotate' }).click();
  const zoomIn = page.getByRole('button', { name: 'Zoom in' });
  const hint = page.getByText('Enter to apply · Esc to cancel');
  await zoomIn.focus();
  await expect(async () => {
    await page.keyboard.down('Enter');
    await expect(zoomIn).toBeDisabled({ timeout: 50 });
  }).toPass();
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await expect(hint).toBeVisible();
  await page.keyboard.up('Enter');
  await page.keyboard.press('Enter');
  await expect(hint).toBeHidden();
});

test('REQ-031 scrolls only the colors when there are 256, and gives the focus back to the button of the dialog', async ({
  page,
}) => {
  await createProject(page);
  await page.getByRole('button', { name: 'Add Image…' }).click();
  const colors = Array.from({ length: 255 }, (_, index) => `0000${index.toString(16).padStart(2, '0')}ff`);
  await page.getByLabel('Palette (RRGGBBAA)').fill(['00000000', ...colors].join(' '));
  await page.getByRole('dialog').getByRole('button', { name: 'Add image' }).click();
  const current = page.getByRole('group', { name: 'Current color' });
  const before = await current.boundingBox();
  await page.getByRole('button', { name: 'Color 255', exact: true }).click();
  await expect(current).toHaveText('255#0000FEFF');
  expect(await current.boundingBox()).toEqual(before);
  expect(await page.evaluate(() => window.scrollY)).toBe(0);
  const edit = page.getByRole('button', { name: 'Edit color…' });
  await edit.focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('l');
  await page.keyboard.press('Escape');
  await expect(edit).toBeFocused();
  await expect(page.getByRole('button', { name: 'Pencil' })).toHaveAttribute('aria-pressed', 'true');
});

test('REQ-031 deletes a color with the keys alone, keeps the picture and leaves the focus on the button of the dialog', async ({
  page,
}) => {
  await openImage(page);
  const canvas = page.getByLabel('Canvas');
  await page.getByRole('button', { name: 'Color 5', exact: true }).click();
  await canvas.click();
  const picture = () => canvas.evaluate((node) => node instanceof HTMLCanvasElement && node.toDataURL());
  const before = await picture();
  await page.getByRole('button', { name: 'Color 3', exact: true }).click();
  const edit = page.getByRole('button', { name: 'Edit color…' });
  await edit.focus();
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Delete color' }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog')).toBeHidden();
  await expect(edit).toBeFocused();
  await expect(page.getByRole('button', { name: 'Color 15', exact: true })).toHaveCount(0);
  expect(await picture()).toBe(before);
  await page.keyboard.press('Control+z');
  await expect(page.getByRole('button', { name: 'Color 15', exact: true })).toHaveCount(1);
  expect(await picture()).toBe(before);
});

test('REQ-031 focuses the transparent color after the only other one is deleted from the keyboard', async ({
  page,
}) => {
  await createProject(page);
  await page.getByRole('button', { name: 'Add Image…' }).click();
  await page.getByLabel('Palette (RRGGBBAA)').fill('00000000 ff0000ff');
  await page.getByRole('dialog').getByRole('button', { name: 'Add image' }).click();
  const edit = page.getByRole('button', { name: 'Edit color…' });
  await edit.focus();
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Delete color' }).focus();
  await page.keyboard.press('Enter');
  await expect(edit).toBeDisabled();
  await expect(page.getByRole('button', { name: 'Color 0', exact: true })).toBeFocused();
});

test('REQ-009 and REQ-031 leave the keys to the canvas after a dialog opened with the mouse closes', async ({
  page,
}) => {
  await openImage(page);
  const canvas = page.getByLabel('Canvas');
  await page.getByRole('button', { name: 'Edit color…' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toBeHidden();
  await page.keyboard.press('l');
  await expect(page.getByRole('button', { name: 'Line' })).toHaveAttribute('aria-pressed', 'true');
  const before = await canvas.boundingBox();
  await canvas.hover();
  await page.keyboard.down('Space');
  await page.mouse.down();
  await page.mouse.move((before?.x ?? 0) + (before?.width ?? 0) / 2 + 40, (before?.y ?? 0) + (before?.height ?? 0) / 2);
  await page.mouse.up();
  await page.keyboard.up('Space');
  expect((await canvas.boundingBox())?.x).toBe((before?.x ?? 0) + 40);
  await expect(page.getByRole('dialog')).toBeHidden();
  await expect(page.getByRole('button', { name: 'Undo' })).toBeDisabled();
});

test('REQ-010 focuses the selected layer after a deletion from the keyboard, and the canvas after one with the mouse', async ({
  page,
}) => {
  await openImage(page);
  for (let count = 0; count < 3; count++) await page.getByRole('button', { name: 'Add layer' }).click();
  const remove = page.getByRole('dialog').getByRole('button', { name: 'Delete layer' });
  for (const [deleted, selected] of [
    ['Layer 1', 'Layer 4'],
    ['Layer 4', 'Layer 3'],
  ]) {
    await page.getByRole('button', { name: `Edit — ${deleted}…` }).focus();
    await page.keyboard.press('Enter');
    await remove.focus();
    await page.keyboard.press('Enter');
    const next = page.getByRole('button', { name: selected, exact: true });
    await expect(next).toBeFocused();
    await expect(next).toHaveAttribute('aria-pressed', 'true');
  }
  await page.getByRole('button', { name: 'Edit — Layer 3…' }).click();
  await remove.click();
  await expect(page.getByRole('button', { name: 'Layer 3', exact: true })).toBeHidden();
  await expect(page.getByRole('region', { name: 'Viewport' })).toBeFocused();
});

test('REQ-010 renames a layer from the keyboard and gives the focus back to the button of its row', async ({
  page,
}) => {
  await openImage(page);
  await page.getByRole('button', { name: 'Add layer' }).click();
  await page.getByRole('button', { name: 'Edit — Layer 1…' }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog').getByLabel('Name')).toBeFocused();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('Sky');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Edit — Sky…' })).toBeFocused();
  await expect(page.getByRole('button', { name: 'Layer 2', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

test('REQ-010 scrolls only the list of layers, which takes the free height, and shows the selected one again', async ({
  page,
}) => {
  await page.setViewportSize({ width: 640, height: 700 });
  await openImage(page);
  await page.getByRole('button', { name: 'Duplicate', exact: true }).click();
  const add = page.getByRole('button', { name: 'Add layer' });
  for (let count = 0; count < 15; count++) await add.click();
  const frames = await page.getByRole('region', { name: 'Frames' }).boundingBox();
  const bottom = await add.boundingBox();
  expect(frames && bottom && bottom.y + bottom.height).toBeGreaterThan(frames?.y ?? Infinity);
  await expect(add).toBeInViewport({ ratio: 1 });
  const last = await page.getByRole('button', { name: 'Delete frame' }).boundingBox();
  expect(frames && last && last.x + last.width).toBeLessThanOrEqual((frames?.x ?? 0) + (frames?.width ?? 0));
  const first = page.getByRole('button', { name: 'Layer 1', exact: true });
  await expect(first).not.toBeInViewport();
  await page.getByRole('tab', { name: 'Console check' }).click();
  for (let count = 0; count < 15; count++) await page.keyboard.press('ControlOrMeta+z');
  for (let count = 0; count < 15; count++) await page.keyboard.press('ControlOrMeta+y');
  await page.getByRole('tab', { name: 'Layers' }).click();
  await expect(first).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => window.scrollY)).toBe(0);
  expect(await add.boundingBox()).toEqual(bottom);
});

test('REQ-010 and REQ-031 keep the palette above the layers in one column beside the canvas, both usable in a low window', async ({
  page,
}) => {
  await page.setViewportSize({ width: 640, height: 600 });
  await createProject(page);
  await page.getByRole('button', { name: 'Add Image…' }).click();
  const colors = Array.from({ length: 255 }, (_, index) => `0000${index.toString(16).padStart(2, '0')}ff`);
  await page.getByLabel('Palette (RRGGBBAA)').fill(['00000000', ...colors].join(' '));
  await page.getByRole('dialog').getByRole('button', { name: 'Add image' }).click();
  await page.getByRole('button', { name: 'Duplicate', exact: true }).click();
  const add = page.getByRole('button', { name: 'Add layer' });
  for (let count = 0; count < 15; count++) await add.click();
  const column = page.getByRole('complementary');
  await expect(column).toHaveCount(1);
  const current = page.getByRole('group', { name: 'Current color' });
  const tabs = page.getByRole('tablist');
  const [view, side, row, tabRow] = await Promise.all(
    [page.getByRole('region', { name: 'Viewport' }), column, current, tabs].map((part) => part.boundingBox()),
  );
  if (!view || !side || !row || !tabRow) throw new Error('A part of the page is hidden');
  expect(side.x).toBeGreaterThanOrEqual(view.x + view.width);
  const [frames, tools] = await Promise.all(
    [page.getByRole('region', { name: 'Frames' }), page.getByRole('group', { name: 'Tools', exact: true })].map(
      (part) => part.boundingBox(),
    ),
  );
  if (!frames || !tools) throw new Error('A part of the page is hidden');
  expect([side.x + side.width, side.y, side.y + side.height]).toEqual([640, tools.y + tools.height, 600]);
  expect([frames.x, frames.x + frames.width, frames.y + frames.height]).toEqual([0, side.x, 600]);
  expect(tabRow.y).toBeGreaterThanOrEqual(row.y + row.height);
  expect(tabRow.y - row.y).toBeLessThanOrEqual(side.height / 2);
  await page.getByRole('button', { name: 'Color 255', exact: true }).click();
  await page.getByRole('button', { name: 'Layer 1', exact: true }).click();
  await expect(current).toHaveText('255#0000FEFF');
  expect(await current.boundingBox()).toEqual(row);
  const names = ['Edit color…', 'Color 255', 'Layer 1', 'Add layer', 'Move up', 'Move down'];
  for (const name of names) await expect(page.getByRole('button', { name, exact: true })).toBeInViewport({ ratio: 1 });
  await page.getByRole('button', { name: 'Reset' }).focus();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Hide side panel' })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Edit color…' })).toBeFocused();
});

test('REQ-010 and REQ-020 put the tiles above the layers of a map in the same column, wide enough for a layer name', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 800 });
  await openImage(page);
  const column = page.getByRole('complementary');
  const before = await column.boundingBox();
  await page.getByRole('link', { name: 'Untitled' }).click();
  await chooseCardAction(page, 'Image 1', 'Rename…');
  const longName = 'Forest stage '.repeat(24).slice(0, 300);
  await page.getByRole('dialog').getByLabel('Name').fill(longName);
  await page.getByRole('dialog').getByRole('button', { name: 'Rename' }).click();
  await chooseCardAction(page, longName, 'Tiles…');
  await page.getByRole('dialog').getByRole('checkbox').check();
  await page.getByRole('dialog').getByRole('button', { name: 'Save tiles' }).click();
  await chooseAsset(page, 'Add Map…');
  await page.getByRole('dialog').getByRole('button', { name: 'Add map' }).click();
  await expect(column).toHaveCount(1);
  expect(await column.boundingBox()).toEqual(before);
  await page.setViewportSize({ width: 640, height: 420 });
  const [tiles, layers] = await Promise.all(
    ['Tiles to place', 'Layers'].map((name) => column.getByRole('group', { name }).boundingBox()),
  );
  expect(tiles && layers && tiles.y + tiles.height <= layers.y).toBe(true);
  await page.setViewportSize({ width: 1440, height: 800 });
  await page.getByRole('button', { name: 'Edit — Layer 1…' }).click();
  await page.getByRole('dialog').getByLabel('Name').fill('Character outline');
  await page.getByRole('dialog').getByRole('button', { name: 'Save changes' }).click();
  const name = page.getByRole('button', { name: 'Character outline', exact: true });
  expect(await name.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
});

test('REQ-033 folds the panels away from the canvas, keeps what they show and lets no key into them', async ({
  page,
}) => {
  await page.setViewportSize({ width: 640, height: 600 });
  await openImage(page);
  for (let count = 0; count < 15; count++) await page.getByRole('button', { name: 'Add layer' }).click();
  for (let count = 0; count < 11; count++) await page.getByRole('button', { name: 'Duplicate', exact: true }).click();
  const canvas = page.getByRole('region', { name: 'Viewport' });
  const side = page.getByRole('complementary');
  const bottom = page.getByRole('region', { name: 'Frames' });
  const lists = [
    page.getByRole('button', { name: 'Layer 9', exact: true, includeHidden: true }),
    page.getByLabel('Frame 6', { exact: true }),
  ];
  for (const item of lists) await item.scrollIntoViewIfNeeded();
  await lists[1].click();
  const boxes = () => Promise.all([canvas, side, ...lists].map((part) => part.boundingBox()));
  const before = await boxes();
  const hideSide = page.getByRole('button', { name: 'Hide side panel' });
  const corner = await hideSide.boundingBox();
  await hideSide.focus();
  await page.keyboard.press('Enter');
  const showSide = page.getByRole('button', { name: 'Show side panel' });
  await expect(showSide).toBeFocused();
  expect(await showSide.boundingBox()).toEqual(corner);
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Hide frames' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(lists[0]).toBeHidden();
  await expect(lists[1]).toBeHidden();
  const row = await bottom.boundingBox();
  const [view, strip] = await boxes();
  expect(view && before[0] && view.width > before[0].width + 150 && view.height > before[0].height + 100).toBe(true);
  expect(view && strip && row && view.x + view.width <= strip.x && view.y + view.height <= row.y).toBe(true);
  expect(row?.height).toBeLessThan(60);
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Previous frame' })).toBeFocused();
  await page.getByRole('button', { name: 'Frames menu' }).focus();
  await page.keyboard.press('Tab');
  expect(await page.evaluate(() => !document.activeElement?.closest('main'))).toBe(true);
  await page.getByRole('button', { name: 'Show frames' }).click();
  await showSide.click();
  expect(await boxes()).toEqual(before);
  const lastFrame = page.getByLabel('Frame 12', { exact: true });
  await lastFrame.click();
  await hideSide.click();
  await showSide.click();
  const [bottomBox, lastBox] = await Promise.all([bottom.boundingBox(), lastFrame.boundingBox()]);
  expect(bottomBox && lastBox && lastBox.x + lastBox.width <= bottomBox.x + bottomBox.width).toBe(true);
  await page.getByRole('button', { name: 'Play' }).click();
  await hideSide.click({ timeout: 3000 });
  await expect(page.getByRole('button', { name: 'Stop' })).toBeVisible();
});

test('REQ-017 and REQ-033 show the only frame at first, and give its room to the canvas while folded', async ({
  page,
}) => {
  await openImage(page);
  const canvas = page.getByRole('region', { name: 'Viewport' });
  const frame = page.getByRole('button', { name: 'Frame 1', exact: true });
  await expect(frame).toBeInViewport({ ratio: 1 });
  await expect(frame).toHaveAttribute('aria-pressed', 'true');
  const before = await canvas.boundingBox();
  await page.getByRole('button', { name: 'Hide frames' }).click();
  await expect(frame).toBeHidden();
  expect((await canvas.boundingBox())?.height).toBeGreaterThan((before?.height ?? Infinity) + 80);
  await page.getByRole('button', { name: 'Show frames' }).click();
  await expect(frame).toBeInViewport({ ratio: 1 });
  expect(await canvas.boundingBox()).toEqual(before);
});

test('REQ-017 keeps the buttons that add a frame in place, so pressing one again never deletes', async ({ page }) => {
  await openImage(page);
  for (const width of [1280, 640]) {
    await page.setViewportSize({ width, height: 800 });
    for (const name of ['Add frame', 'Duplicate', 'Duplicate flipped']) {
      const box = await page.getByRole('button', { name, exact: true }).boundingBox();
      if (!box) throw new Error(`${name} has no place`);
      await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { clickCount: 4 });
      await expect(page.getByText('5 of 5')).toBeVisible();
      for (let count = 0; count < 4; count += 1) await page.keyboard.press('Control+z');
      await expect(page.getByText('1 of 1')).toBeVisible();
    }
  }
});

test('REQ-017 opens the menu of the frames within the window and gives the keys back to it', async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 600 });
  await openImage(page);
  await page.getByRole('button', { name: 'Duplicate', exact: true }).click();
  const opener = page.getByRole('button', { name: 'Frames menu' });
  const menu = page.getByRole('menu', { name: 'Frames menu' });
  const item = (name: string) => page.getByRole('menuitem', { name });
  for (const toggle of ['Hide frames', 'Show frames']) {
    await opener.focus();
    await page.keyboard.press('Enter');
    await expect(item('Add range…')).toBeFocused();
    await expect(menu).toBeInViewport({ ratio: 1 });
    await page.keyboard.press('Escape');
    await expect(menu).toBeHidden();
    await expect(opener).toBeFocused();
    await page.getByRole('button', { name: toggle }).click();
  }
  await opener.click();
  await menu.click({ position: { x: 2, y: 2 } });
  await page.keyboard.press('p');
  await expect(menu).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play' })).toBeVisible();
  await page.getByRole('region', { name: 'Viewport' }).click({ position: { x: 2, y: 2 } });
  await expect(menu).toBeHidden();
  for (const key of ['Tab', 'Shift+Tab']) {
    await opener.focus();
    await page.keyboard.press('Enter');
    await expect(item('Add range…')).toBeFocused();
    await page.keyboard.press(key);
    await expect(menu).toBeHidden();
    await expect(opener).toBeFocused();
  }
  await opener.focus();
  await page.keyboard.press('Enter');
  await expect(item('Add range…')).toBeFocused();
  await page.keyboard.press('Enter');
  await page.keyboard.type('walk');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'walk · 2' })).toBeVisible();
  await expect(opener).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(item('Add range…')).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Delete range' }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'walk · 2' })).toHaveCount(0);
  await expect(opener).toBeFocused();
});

test('REQ-011 keeps what two tabs draw on different images, while a tab waits for an image open in the other', async ({
  page,
  context,
}) => {
  await openImage(page);
  await page.getByRole('link', { name: 'Untitled' }).click();
  await chooseAsset(page, 'Add Image…');
  await page.getByRole('dialog').getByRole('button', { name: 'Add image' }).click();
  await page.getByLabel('Canvas').click({ position: { x: 12 * 2 + 6, y: 6 } });
  const other = await context.newPage();
  await other.goto('./');
  await other.getByRole('link', { name: /^Image 2/ }).click();
  await expect(other.getByRole('status')).toHaveText(
    'This image is open in another tab. It will open here when you leave it there.',
  );
  await other.getByRole('link', { name: 'Untitled' }).click();
  await other.getByRole('link', { name: /^Image 1/ }).click();
  await other.getByLabel('Canvas').click({ position: { x: 12 * 5 + 6, y: 6 } });
  await page.getByLabel('Canvas').click({ position: { x: 12 * 3 + 6, y: 6 } });
  await expect.poll(() => savedPixels(other)).toMatch(/^(00){5}01(00)+$/);
  await other.goto(page.url());
  await expect(other.getByRole('status')).toHaveText(/^This image is open in another tab/);
  await page.getByRole('link', { name: 'Untitled' }).click();
  await expect(other.getByLabel('Canvas')).toBeVisible();
  expect([await pixel(other, 2, 0), await pixel(other, 3, 0)]).toEqual([
    [24, 24, 24, 255],
    [24, 24, 24, 255],
  ]);
  await page.getByRole('link', { name: /^Image 1/ }).click();
  await expect(page.getByLabel('Canvas')).toBeVisible();
  expect(await pixel(page, 5, 0)).toEqual([24, 24, 24, 255]);
});

test('REQ-028 shows reload reconnect failure near the top of main on both pages and keeps MCP Connected visible on narrow headers', async ({
  page,
}) => {
  await openImage(page);
  await page.evaluate(() => sessionStorage.setItem('chiyogami.bridgeCode:/some/path', '1-f00d'));
  await page.reload();
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('Could not connect');
  const headerBox = await page.getByRole('banner').boundingBox();
  const editAlertBox = await alert.boundingBox();
  expect(headerBox && editAlertBox && editAlertBox.y >= headerBox.y + headerBox.height - 2).toBe(true);
  expect(editAlertBox && editAlertBox.y < 200).toBe(true);

  await page.getByRole('link', { name: 'Untitled' }).click();
  const manageAlertBox = await alert.boundingBox();
  expect(headerBox && manageAlertBox && manageAlertBox.y >= headerBox.y + headerBox.height - 2).toBe(true);
  expect(manageAlertBox && manageAlertBox.y < 200).toBe(true);
  await page.getByRole('button', { name: 'Dismiss' }).click();
  await expect(alert).toHaveCount(0);

  await page.addInitScript(() => {
    class FakeSocket extends EventTarget {
      constructor() {
        super();
        setTimeout(() => this.dispatchEvent(new Event('open')), 0);
      }
      send() {}
      close() {}
    }
    Object.defineProperty(window, 'WebSocket', { value: FakeSocket });
  });
  await page.setViewportSize({ width: 420, height: 600 });
  await page.goto('./');
  await page.getByRole('button', { name: 'MCP' }).click();
  await expect(page.getByRole('menuitem', { name: 'Connect…' })).toBeFocused();
  await page.getByRole('menuitem', { name: 'Connect…' }).click();
  await page.getByRole('textbox', { name: 'Connection code' }).fill('1-f00d');
  await page.getByRole('dialog').getByRole('button', { name: 'Connect' }).click();
  const indicator = page.getByText('MCP Connected');
  await expect(indicator).toBeVisible();
  const box = await indicator.boundingBox();
  expect(box && box.x >= 0 && box.x + box.width <= 420).toBe(true);
});

test('REQ-014 shows an edit of an AI client at once, saves it, keeps it after a reload, and undoes it for the person', async ({
  page,
}) => {
  await openImage(page);
  const mcp = await startMcp();
  try {
    await connect(page, mcp);

    const paint = async (x: number, rows: string[]) => {
      const { revision, images } = JSON.parse((await mcp.call('get_project')).text);
      const { isError } = await mcp.call('set_pixels', {
        layer: images[0].layers[0].id,
        x,
        y: 0,
        rows,
        expected_revision: revision,
      });
      expect(isError).toBe(false);
    };
    await paint(1, ['01']);
    expect(await pixel(page, 1, 0)).toEqual([24, 24, 24, 255]);
    await expect.poll(async () => (await savedPixels(page)).slice(0, 6)).toBe('000100');

    await page.reload();
    await expect(page.getByText('MCP Connected')).toBeVisible();
    await expect.poll(() => pixel(page, 1, 0)).toEqual([24, 24, 24, 255]);
    await expect(page.getByRole('button', { name: 'Undo' })).toBeDisabled();

    await paint(2, ['01']);
    expect(await pixel(page, 2, 0)).toEqual([24, 24, 24, 255]);
    await page.getByRole('button', { name: 'Undo' }).click();
    await expect.poll(() => pixel(page, 2, 0)).toEqual([0, 0, 0, 0]);
    expect(await pixel(page, 1, 0)).toEqual([24, 24, 24, 255]);
    expect(JSON.parse((await mcp.call('get_project')).text).can_redo).toBe(true);
  } finally {
    mcp.stop();
  }
});

test('REQ-012, REQ-014 and REQ-028 lets the next AI client of the resident server edit the page connected with the code of the one before', async ({
  page,
}) => {
  await openImage(page);
  const server = await startResidentMcp();
  try {
    await connect(page, await server.connect());

    const next = await server.connect();
    const { revision, images } = JSON.parse((await next.call('get_project')).text);
    const { isError } = await next.call('set_pixels', {
      layer: images[0].layers[0].id,
      x: 1,
      y: 0,
      rows: ['01'],
      expected_revision: revision,
    });
    expect(isError).toBe(false);
    expect(await pixel(page, 1, 0)).toEqual([24, 24, 24, 255]);
  } finally {
    server.stop();
  }
});

test('REQ-012 and REQ-028 saves, exports, opens and creates files of the project on the page for an AI client', async ({
  page,
}, testInfo) => {
  const folder = testInfo.outputPath('projects');
  await mkdir(folder, { recursive: true });
  const mcp = await startMcp('--dir', folder);
  const call = async (name: string, input: object = {}) => {
    const { isError, text } = await mcp.call(name, input);
    const answer = JSON.parse(text);
    return isError ? answer.error : answer;
  };
  const change = async (name: string, input: object = {}) =>
    call(name, { ...input, expected_revision: (await call('get_project')).revision });
  const title = (name: string) => page.getByRole('heading', { name, level: 2, exact: true });
  try {
    await page.goto('./');
    await connect(page, mcp);
    await call('create_project', { name: 'Town' });
    await expect(title('Town')).toBeVisible();
    const { image_id: image } = await change('add_image', {
      name: 'Tree',
      width: 8,
      height: 8,
      palette: ['#00000000', '#334455FF'],
    });
    await change('set_tile_size', { image, tile_size: [8, 8] });
    await change('add_map', { name: 'Village', width: 2, height: 1, tile_size: [8, 8] });
    expect(await call('create_project', { name: 'Next' })).toBe('UnsavedChanges');
    expect((await change('save_project', { path: 'town.chiyogami.json' })).path).toBe('town.chiyogami.json');

    await page.getByRole('link', { name: 'Tree' }).click();
    await expect(page.locator('canvas').first()).toBeVisible();
    const layer = (await call('get_project')).images[0].layers[0].id;
    await change('flood_fill', { layer, at: [0, 0], color: 1 });
    expect(await call('create_project', { name: 'Next', discard_changes: true })).toBe('NotOpenInPage');
    expect((await change('save_project')).path).toBe('town.chiyogami.json');
    expect((await change('export_sheet', { path: 'tree.png' })).json_path).toBe('tree.json');
    expect((await change('export_map', { path: 'town.tmj' })).path).toBe('town.tmj');
    expect(await readdir(folder)).toEqual(
      expect.arrayContaining(['town.chiyogami.json', 'tree.png', 'tree.json', 'town.tmj', 'town.png']),
    );
    const saved = JSON.parse(await readFile(join(folder, 'town.chiyogami.json'), 'utf8'));
    expect(saved.images[0].frames[0].cels[0].pixels).toBe('01'.repeat(64));

    await page.getByRole('link', { name: 'Town', exact: true }).click();
    await expect(title('Town')).toBeVisible();
    expect(await call('create_project', { name: 'Next' })).toMatchObject({ name: 'Next' });
    await expect(title('Next')).toBeVisible();
    await call('open_project', { path: 'town.chiyogami.json' });
    await expect(title('Town')).toBeVisible();
    await page.reload();
    await expect(title('Town')).toBeVisible();
    await expect(page.getByRole('link', { name: 'Tree' })).toBeVisible();
  } finally {
    mcp.stop();
  }
});
