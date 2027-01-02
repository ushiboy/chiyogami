// @vitest-environment jsdom
import { locks } from 'node:worker_threads';
import { crc32, deflateSync } from 'node:zlib';

import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { IDBFactory, IDBObjectStore } from 'fake-indexeddb';
import { unzipSync } from 'fflate';
import { StrictMode } from 'react';
import { BrowserRouter } from 'react-router';
import { beforeEach, afterEach, describe, expect, it, type MockInstance, onTestFinished, vi } from 'vitest';

import { App } from './App';
import * as bridge from './bridge/connectBridge';
import { Autosave } from './editor/autosave';
import * as core from './editor/core';
import { closeTabs, failWrites, openTab } from './editor/tabsForTests';
import {
  HERO,
  projectWithImage,
  TOWN,
  TOWN_PROJECT,
  TOWN_WITH_MAP,
  townWithMapAsLargeAsCanBeSaved,
  TREE,
  TREE_FRAME,
  TREE_LAST_FRAME,
} from './editor/townForTests';
import { DEFAULTS, exportStem } from './Files';

const READING_TOOLS = ['get_project', 'get_pixels', 'get_tiles', 'preview_image', 'check_console', 'get_console'];
const PROJECT_WITH_NUMBERED_IDS = JSON.stringify({
  schema_version: 5,
  id: 'project-1',
  name: 'Star',
  images: [
    {
      id: 'image-1',
      name: 'Image 1',
      width: 1,
      height: 1,
      palette: ['#00000000'],
      layers: [{ id: 'layer-1', name: 'Layer 1', visible: true, locked: false }],
      frames: [{ id: 'frame-1', duration_ms: 100, cels: [{ layer_id: 'layer-1', pixels: '00' }] }],
      ranges: [],
      tiles: null,
    },
  ],
  maps: [],
});
const PROJECT_WITH_UUIDS = PROJECT_WITH_NUMBERED_IDS.replaceAll(
  /"(?:project|image|layer|frame)-1"/gu,
  '"e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4"',
);
const V3_PROJECT = JSON.stringify({
  schema_version: 3,
  id: 'e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4',
  name: 'Old',
  palettes: [{ id: 'ab7f0e7a-8cab-4bc0-8e64-9aa9cfd81fd1', colors: ['#00000000'] }],
  images: [
    {
      id: '9de102c3-2d79-4e06-b13a-18b7d412f71c',
      width: 1,
      height: 1,
      palette_id: 'ab7f0e7a-8cab-4bc0-8e64-9aa9cfd81fd1',
      layers: [{ id: '84a3ed87-a6c9-4b91-991f-aa967e1946c8', name: 'Layer 1', visible: true, locked: false }],
      frames: [
        {
          id: '8ae226ed-b6a8-4695-adfa-cba293d36485',
          duration_ms: 100,
          cels: [{ layer_id: '84a3ed87-a6c9-4b91-991f-aa967e1946c8', pixels: '00' }],
        },
      ],
      ranges: [],
    },
  ],
});
const [VILLAGE] = JSON.parse(TOWN_WITH_MAP).maps;
const EMPTY_ROWS = [
  [0, 0, 0],
  [0, 0, 0],
];
const SELECTION_TOOLS = ['Cut', 'Copy', 'Paste', 'Delete', 'Flip horizontal', 'Flip vertical', 'Rotate'];
const LONG_NAME_PROJECT = projectNamed('x'.repeat(301));
const LARGE_PROJECT = { timeout: 30_000 };

const resizeObservers = new Set<() => void>();

beforeEach(() => {
  history.replaceState(null, '', '/');
  resizeObservers.clear();
  vi.stubGlobal('indexedDB', new IDBFactory());
  thumbnailObservers();
  dialogs();
  document.addEventListener('click', pressPopoverButton);
  vi.stubGlobal(
    'ResizeObserver',
    class {
      report: () => void;
      constructor(report: () => void) {
        this.report = report;
      }
      observe() {
        resizeObservers.add(this.report);
      }
      disconnect() {
        resizeObservers.delete(this.report);
      }
    },
  );
});

afterEach(() => {
  cleanup();
  Reflect.deleteProperty(HTMLDialogElement.prototype, 'showModal');
  Reflect.deleteProperty(HTMLDialogElement.prototype, 'close');
  Reflect.deleteProperty(HTMLElement.prototype, 'hidePopover');
  document.removeEventListener('click', pressPopoverButton);
  sessionStorage.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function projectNamed(name: string) {
  return PROJECT_WITH_UUIDS.replace('Star', name);
}

function Page() {
  return (
    <BrowserRouter>
      <App />
    </BrowserRouter>
  );
}

async function openImage() {
  fireEvent.click(await screen.findByRole('link', { name: / px · / }));
  return screen.findByLabelText<HTMLCanvasElement>('Canvas');
}

function manage() {
  fireEvent.click(projectLink());
}

function projectLink() {
  return within(screen.getByRole('banner')).getByRole('link', { name: (_name, link) => !link.closest('nav') });
}

function openDrawer() {
  fireEvent.click(button('Assets'));
}

function shownProject() {
  return screen.getAllByRole('heading', { level: 2 }).find((heading) => !heading.closest('dialog'))?.textContent;
}

function savesOf(put: MockInstance<IDBObjectStore['put']>) {
  return put.mock.calls.filter(([, key]) => key === 'latest').length;
}

function warnsOnClose() {
  return !window.dispatchEvent(new Event('beforeunload', { cancelable: true }));
}

function saveProblem() {
  return screen.queryByText(/^(Save failed|Storage unavailable|Can't open saved data)$/)?.closest('[role="alert"]')
    ?.textContent;
}

async function saved() {
  await vi.waitFor(() => expect(warnsOnClose()).toBe(false));
}

function canvasApi() {
  const putImageData = vi.fn();
  vi.stubGlobal(
    'ImageData',
    class {
      data: Uint8ClampedArray;
      width: number;
      constructor(data: Uint8ClampedArray, width: number) {
        this.data = data;
        this.width = width;
      }
    },
  );

  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (this: HTMLCanvasElement) {
    return Object.assign(Object.create(null), { putImageData: this.dataset.picture ? vi.fn() : putImageData });
  });
  return putImageData;
}

function resizeViewport() {
  act(() => {
    for (const report of resizeObservers) report();
  });
}

function button(name: string) {
  return screen.getByRole('button', { name });
}

function dismissal(message: string | RegExp) {
  const { nextElementSibling } = screen.getByText(message);
  expect(nextElementSibling).toHaveProperty('title', 'Dismiss');
  return nextElementSibling ?? document.body;
}

function menuItems(root: ParentNode = document) {
  return [...root.querySelectorAll<HTMLElement>('[role="menuitem"]')];
}

function menuItem(name: string, root: ParentNode = document) {
  const item = menuItems(root).find(({ textContent }) => textContent === name);
  if (!item) throw new Error(`No menu has ${name}`);
  return item;
}

function menuButton(item: HTMLElement) {
  return document.querySelector<HTMLElement>(`[popovertarget="${item.closest('[popover]')?.id}"]`);
}

function chooseMenuItem(name: string, root: ParentNode = document) {
  const item = menuItem(name, root);
  menuButton(item)?.click();
  fireEvent.click(item);
}

function placeOf({ style }: HTMLElement) {
  return [screen.getByLabelText('Zoom').textContent, style.left, style.top];
}

function scrollbar(axis: string) {
  const bar = screen.getByRole('scrollbar', { name: `Scroll ${axis}ly` });
  return Object.assign(bar, { setPointerCapture: vi.fn(), hasPointerCapture: () => true });
}

function selectionPosition() {
  const { left, top } = screen.getByLabelText('Selection').style;
  return [left, top];
}

function toolbarTitles() {
  return within(screen.getByRole('group', { name: 'Tools' }))
    .getAllByRole('button')
    .map(({ title }) => title);
}

function selectionTools() {
  const group = screen.queryByRole('group', { name: 'Selection tools' });
  if (!group) return [];
  expect(within(group).getAllByRole('button')).toHaveLength(SELECTION_TOOLS.length);
  return SELECTION_TOOLS.map(
    (name) => name + (within(group).getByRole('button', { name }).matches(':disabled') ? ' off' : ''),
  );
}

function currentColor() {
  return screen.getByRole('group', { name: 'Current color' }).textContent;
}

function openColor(title: 'Add color' | 'Edit color', fields: { RGB?: string; Alpha?: string } = {}) {
  fireEvent.click(button(`${title}…`));
  const dialog = within(screen.getByRole('dialog', { name: title }));
  for (const [label, value] of Object.entries(fields))
    fireEvent.input(dialog.getByLabelText(label), { target: { value } });
  return {
    values: () => ['RGB', 'Alpha'].map((label) => dialog.getByLabelText<HTMLInputElement>(label).value),
    issue: () => dialog.queryByRole('alert')?.textContent,
    cancel: () => fireEvent.click(dialog.getByRole('button', { name: 'Cancel' })),
    delete: () => fireEvent.click(dialog.getByRole('button', { name: 'Delete color' })),
    save: () =>
      fireEvent.click(dialog.getByRole('button', { name: title === 'Add color' ? 'Add color' : 'Save changes' })),
  };
}

async function saveColor(...args: Parameters<typeof openColor>) {
  openColor(...args).save();
  await dialogClosed();
}

function openLayer(layer: string) {
  fireEvent.click(button(`Edit — ${layer}…`));
  const dialog = within(screen.getByRole('dialog', { name: 'Edit layer' }));
  const name = dialog.getByRole<HTMLInputElement>('textbox', { name: 'Name' });
  return {
    name,
    issue: () => dialog.queryByRole('alert')?.textContent,
    type: (value: string) => fireEvent.change(name, { target: { value } }),
    press: (action: 'Save changes' | 'Delete layer' | 'Cancel') =>
      fireEvent.click(dialog.getByRole('button', { name: action })),
  };
}

async function dialogClosed() {
  await vi.waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
}

async function deleteLayer(layer: string) {
  openLayer(layer).press('Delete layer');
  await dialogClosed();
}

function layerButtons() {
  const group = within(screen.getByRole('group', { name: /^Layers/ }));
  return group.getAllByRole('button').filter((entry) => entry.ariaPressed && !entry.ariaLabel);
}

function zoomEnds() {
  return ['Zoom out', 'Zoom in'].map((name) => button(name).matches(':disabled'));
}

function layerOrder() {
  return layerButtons().map((entry) => entry.textContent);
}

describe('App', () => {
  it('offers the connection to chiyogami-mcp only once the wasm core is ready', async () => {
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    render(<Page />);

    expect(screen.queryByRole('button', { name: 'MCP' })).toBeNull();
    expect(await screen.findByRole('button', { name: 'MCP' })).toBeDefined();
  });

  it('REQ-028 shows reload auto-reconnect failure at the top of the main body without clearing unrelated notices', async () => {
    await seedDefaultProject();
    canvasApi();
    let events: bridge.BridgeEvents | undefined;
    vi.spyOn(bridge, 'connectBridge').mockImplementationOnce((_code, _tools, given) => {
      events = given;
      return () => {};
    });
    history.replaceState(null, '', '/images/00000000-0000-4000-8000-000000000000');
    sessionStorage.setItem('chiyogami.bridgeCode:', '1-f00d');
    render(<Page />);
    await screen.findByText('1 image');
    expect(screen.getByText('This project has no image at that address.')).toBeDefined();
    act(() => events?.onClose());
    expect(screen.getByText('This project has no image at that address.')).toBeDefined();
    expect(screen.getByText(/Could not connect/)).toBeDefined();
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(dismissal(/Could not connect/));
    expect(screen.queryByText(/Could not connect/)).toBeNull();
    expect(screen.getByText('This project has no image at that address.')).toBeDefined();
  });
});
it('REQ-001 opens an empty screen when nothing is saved, lets the user create, rename, or open via the Project menu, and handles 0 images', async () => {
  const { call } = agent();
  canvasApi();
  render(<Page />);
  await screen.findByRole('button', { name: 'New…' });
  expect(document.title).toBe('chiyogami');
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(button('Project').getAttribute('aria-haspopup')).toBe('menu');
  expect(button('Asset').getAttribute('aria-haspopup')).toBe('menu');
  expect(button('Asset')).toHaveProperty('disabled', true);
  expect(menuItems().map(({ textContent }) => textContent)).toEqual([
    'New…',
    'Open…',
    'Rename…',
    'Download',
    'Add Image…',
    'Add Map…',
    'Import PNG…',
    'Connect…',
    'Disconnect',
  ]);
  expect(menuItem('New…')).toHaveProperty('disabled', false);
  expect(menuItem('Open…')).toHaveProperty('disabled', false);
  expect(menuItem('Rename…')).toHaveProperty('disabled', true);
  expect(menuItem('Download')).toHaveProperty('disabled', true);
  expect(call('get_project')).toMatchObject({ isError: true, answer: { error: 'NoProject' } });
  expect(call('get_console', { console: 'snes' })).toEqual({ isError: false, answer: { tile_limit: 16 } });

  fireEvent.click(button('New…'));
  const dialog = within(screen.getByRole('dialog', { name: 'New project' }));
  expect(dialog.queryByLabelText('Width')).toBeNull();
  expect(dialog.queryByLabelText('Height')).toBeNull();
  expect(dialog.queryByLabelText(/Palette/)).toBeNull();
  expect(dialogButtons()).toEqual(['Cancel', 'Create']);
  fireEvent.change(dialog.getByLabelText('Name'), { target: { value: 'Fresh' } });
  fireEvent.click(dialog.getByRole('button', { name: 'Create' }));
  await dialogClosed();
  expect(screen.queryByRole('button', { name: 'Replace' })).toBeNull();
  expect(shownProject()).toBe('Fresh');
  expect(document.title).toBe('Fresh – chiyogami');
  expect(button('Asset')).toHaveProperty('disabled', false);
  expect(menuItem('Rename…')).toHaveProperty('disabled', false);
  expect(menuItem('Download')).toHaveProperty('disabled', false);
  expect(screen.getByText(/no assets yet/i)).toBeDefined();
  expect(button('Add Image…')).toBeDefined();
  expect(button('Import PNG…')).toBeDefined();
  expect(screen.queryByRole('button', { name: 'Add Map…' })).toBeNull();
  expect(call('get_project').answer).toMatchObject({ name: 'Fresh', images: [] });

  chooseMenuItem('Rename…');
  const rename = within(screen.getByRole('dialog', { name: 'Rename project' }));
  expect(rename.getByLabelText<HTMLInputElement>('Name').value).toBe('Fresh');
  fireEvent.change(rename.getByLabelText('Name'), { target: { value: '   ' } });
  fireEvent.click(rename.getByRole('button', { name: 'Rename' }));
  expect(await rename.findByRole('alert')).toBeDefined();
  fireEvent.change(rename.getByLabelText('Name'), { target: { value: 'Renamed' } });
  fireEvent.click(rename.getByRole('button', { name: 'Rename' }));
  await dialogClosed();
  expect(shownProject()).toBe('Renamed');
  expect(document.title).toBe('Renamed – chiyogami');
  expect(call('get_project').answer).toMatchObject({ name: 'Renamed', images: [] });

  fireEvent.click(button('Import PNG…'));
  fireEvent.change(screen.getByLabelText('Project PNG'), {
    target: { files: [new File([indexedPng(2, [0])], 'sprite.png')] },
  });
  await screen.findByRole('button', { name: 'Add to this project' });
  await confirm('Add to this project');
  expect(cardNames()).toEqual(['sprite']);
  expect(document.activeElement).toBe(button('Asset'));
  chooseMenuItem('Delete…', cardNode('sprite'));
  await screen.findByRole('button', { name: 'Delete' });
  await confirm('Delete');
  expect(screen.getByText(/no assets yet/i)).toBeDefined();
  expect(document.activeElement).toBe(button('Add Image…'));

  fireEvent.click(button('Add Image…'));
  const add = within(screen.getByRole('dialog', { name: 'Add image' }));
  expect(add.getByText(/default palette/i)).toBeDefined();
  fireEvent.click(add.getByRole('button', { name: 'Add image' }));
  await screen.findByLabelText('Canvas');
  manage();
  chooseMenuItem('Delete…', cardNode('Image 1'));
  await screen.findByRole('button', { name: 'Delete' });
  await confirm('Delete');
  expect(screen.getByText(/no assets yet/i)).toBeDefined();
  expect(document.activeElement).toBe(button('Add Image…'));
});

it('REQ-001 opens a JSON file directly from the empty screen without replacement confirmation', async () => {
  canvasApi();
  render(<Page />);
  const openBtn = await screen.findByRole('button', { name: 'Open…' });
  const input = screen.getByLabelText('Project JSON');
  const clickSpy = vi.spyOn(input, 'click');
  fireEvent.click(openBtn);
  expect(clickSpy).toHaveBeenCalledTimes(1);
  fireEvent.change(input, { target: { files: [new File([PROJECT_WITH_UUIDS], 'star.chiyogami.json')] } });
  await screen.findByText('1 image');
  expect(screen.queryByRole('button', { name: 'Replace' })).toBeNull();
  expect(shownProject()).toBe('Star');
});

it('REQ-001 asks for replacement confirmation if another tab saves a project while an async JSON open from the empty screen is reading', async () => {
  canvasApi();
  render(<Page />);
  const openBtn = await screen.findByRole('button', { name: 'Open…' });
  const deferred = Promise.withResolvers<ArrayBuffer>();
  const file = new File([PROJECT_WITH_UUIDS], 'star.chiyogami.json');
  vi.spyOn(file, 'arrayBuffer').mockReturnValue(deferred.promise);
  fireEvent.click(openBtn);
  const input = screen.getByLabelText('Project JSON');
  fireEvent.change(input, { target: { files: [file] } });
  const other = await openTab();
  try {
    await other.save.replace(new core.WasmEditor('FromOtherTab'));
    await vi.waitFor(() => expect(shownProject()).toBe('FromOtherTab'));
    deferred.resolve(new TextEncoder().encode(PROJECT_WITH_UUIDS).buffer);
    expect(await screen.findByRole('button', { name: 'Replace' })).toBeDefined();
    expect(shownProject()).toBe('FromOtherTab');
    await confirm('Replace');
    expect(shownProject()).toBe('Star');
  } finally {
    closeTabs();
  }
});

it('REQ-001 ignores Cancel while an empty-screen JSON replacement is committing', async () => {
  canvasApi();
  render(<Page />);
  await screen.findByRole('button', { name: 'Open…' });
  const deferred = Promise.withResolvers<boolean>();
  const origReplace = Autosave.prototype.replace;
  let pending: Promise<boolean> | undefined;
  vi.spyOn(Autosave.prototype, 'replace').mockImplementationOnce(function (this: Autosave, next, onlyIfEmpty) {
    pending = origReplace.call(this, next, onlyIfEmpty);
    return deferred.promise;
  });
  const input = screen.getByLabelText('Project JSON');
  fireEvent.change(input, { target: { files: [new File([PROJECT_WITH_UUIDS], 'star.chiyogami.json')] } });
  await vi.waitFor(() => expect(pending).toBeDefined());
  fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
  expect(screen.getByRole('dialog').hasAttribute('open')).toBe(true);
  if (!pending) throw new Error('Expected replace to run');
  deferred.resolve(await pending);
  await screen.findByText('1 image');
  expect(shownProject()).toBe('Star');
});

it('REQ-008 opens a 32 by 32 canvas and releases the StrictMode session exactly once', async () => {
  await seedDefaultProject();
  const draw = canvasApi();
  const free = vi.spyOn(core.WasmEditor.prototype, 'free');
  const app = render(
    <StrictMode>
      <Page />
    </StrictMode>,
  );
  const canvas = await openImage();
  expect(canvas.getAttribute('width')).toBe('32');
  expect(canvas.getAttribute('height')).toBe('32');
  expect(draw).toHaveBeenCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4096), width: 32 }), 0, 0);
  expect(free).not.toHaveBeenCalled();
  app.unmount();
  expect(free).toHaveBeenCalledTimes(1);
});
async function seedDefaultProject() {
  const project = projectWithImage(
    'Untitled',
    DEFAULTS.width,
    DEFAULTS.height,
    Uint8Array.fromHex(DEFAULTS.colors.join('')),
  );
  const bytes = project.json();
  project.free();
  await new Promise<void>((resolve, reject) => {
    const opening = indexedDB.open('chiyogami:');
    opening.addEventListener('upgradeneeded', () => opening.result.createObjectStore('projects'));
    opening.addEventListener('error', () => reject(opening.error));
    opening.addEventListener('success', () => {
      const database = opening.result;
      const transaction = database.transaction('projects', 'readwrite');
      transaction.objectStore('projects').put(bytes, 'latest');
      transaction.addEventListener('complete', () => {
        database.close();
        resolve();
      });
    });
  });
}

async function workspace() {
  await seedDefaultProject();
  const draw = canvasApi();
  render(<Page />);
  await screen.findByText('1 image');
  draw.mockClear();
  const canvas = await openImage();
  acceptPointers(canvas);
  return { canvas, draw };
}

function acceptPointers(canvas: HTMLElement) {
  vi.spyOn(canvas, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 20, 320, 320));
  Object.assign(canvas, { setPointerCapture: vi.fn(), hasPointerCapture: () => true, releasePointerCapture: vi.fn() });
}

function dot(canvas: HTMLElement, column: number) {
  const point = { pointerId: 1, button: 0, clientX: 15 + 10 * column, clientY: 25 };
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerUp(canvas, point);
}

it('REQ-008 renders a pencil drag in patches and undoes and redoes it once', async () => {
  const { canvas, draw } = await workspace();
  fireEvent.click(button('Color 2'));
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ data: new Uint8ClampedArray([255, 255, 255, 255]) }),
    0,
    0,
  );
  fireEvent.pointerMove(canvas, { pointerId: 1, clientX: 35, clientY: 25 });
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ width: 2, data: new Uint8ClampedArray(8).fill(255) }),
    1,
    0,
  );
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 35, clientY: 25 });
  fireEvent.click(button('Undo'));
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ width: 3, data: new Uint8ClampedArray(12) }), 0, 0);
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
  fireEvent.click(button('Redo'));
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ width: 3, data: new Uint8ClampedArray(12).fill(255) }),
    0,
    0,
  );
});

it.each(['Escape', 'pointercancel', 'lostpointercapture'])('REQ-008 discards a preview on %s', async (reason) => {
  const { canvas, draw } = await workspace();
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  if (reason === 'Escape') fireEvent.keyDown(document, { key: 'Escape' });
  else if (reason === 'pointercancel') fireEvent.pointerCancel(canvas, { pointerId: 1 });
  else fireEvent.lostPointerCapture(canvas, { pointerId: 1 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 35, clientY: 25 });
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 0, 0);
  expect(screen.getByRole('button', { name: 'Undo' }).hasAttribute('disabled')).toBe(true);
});

it('REQ-008 uses the selected tool and clips a captured drag at the canvas edge', async () => {
  const { canvas, draw } = await workspace();
  for (const name of ['Pencil', 'Eraser', 'Line', 'Rectangle', 'Fill']) {
    fireEvent.click(button(name));
    expect(button(name).getAttribute('aria-pressed')).toBe('true');
  }
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 15, clientY: 25 });
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ width: 32 }), 0, 0);
  fireEvent.click(screen.getByRole('button', { name: 'Eraser' }));
  fireEvent.pointerDown(canvas, { pointerId: 2, clientX: 25, clientY: 35, button: 0 });
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 1, 1);
  fireEvent.pointerUp(canvas, { pointerId: 2, clientX: -20, clientY: 35 });
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 0, 1);
});

it.each([
  ['top left', 416, 416, 0],
  ['bottom right', 736.5, 736.5, 31],
])('REQ-008 and REQ-009 keep a press on the %s canvas edge inside the image', async (_edge, clientX, clientY, last) => {
  const { canvas, draw } = await workspace();
  vi.spyOn(canvas, 'getBoundingClientRect').mockReturnValue(new DOMRect(416.5, 416.5, 320, 320));
  const point = { pointerId: 1, button: 0, clientX, clientY };
  const press = () => {
    fireEvent.pointerDown(canvas, point);
    fireEvent.pointerUp(canvas, point);
    expect(screen.queryByRole('alert')).toBeNull();
  };
  press();
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ data: new Uint8ClampedArray([24, 24, 24, 255]) }),
    last,
    last,
  );
  fireEvent.click(button('Color 2'));
  fireEvent.click(button('Color picker'));
  press();
  expect(button('Color 1').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Select'));
  press();
  const { width, height } = screen.getByLabelText('Selection').style;
  expect([...selectionPosition(), width, height]).toEqual([`${last * 16}px`, `${last * 16}px`, '16px', '16px']);
  press();
  expect(selectionPosition()).toEqual([`${last * 16}px`, `${last * 16}px`]);
  expect(button('Copy')).toHaveProperty('disabled', false);
});

it('REQ-008 does not construct an editor when initialisation finishes after unmount', async () => {
  const constructor = vi.spyOn(core, 'WasmEditor');
  const app = render(<Page />);
  app.unmount();
  await core.loadCore();
  expect(constructor).not.toHaveBeenCalled();
});

it('REQ-008 shows why the Wasm core did not start', async () => {
  vi.spyOn(core, 'loadCore').mockRejectedValueOnce(new Error('Wasm is blocked'));
  render(<Page />);
  expect((await screen.findByRole('alert')).textContent).toBe('Wasm is blocked');
});

it('REQ-008 displays Canvas errors while keeping the bridge available', async () => {
  await seedDefaultProject();
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  render(<Page />);
  await openImage();
  expect((await screen.findByRole('alert')).textContent).toContain('Canvas rendering is unavailable');
  expect(button('MCP')).toBeDefined();
});
type Reply = {
  isError: boolean;
  image?: string;
  answer: { images?: { layers: { id: string }[] }[] } & Record<string, unknown>;
};

function agent() {
  const tools = new Map<string, WebMCP.ModelContextTool>();
  const signals: AbortSignal[] = [];
  const registerTool = async (tool: WebMCP.ModelContextTool, { signal }: { signal: AbortSignal }) => {
    tools.set(tool.name, tool);
    signals.push(signal);
  };
  Object.defineProperty(document, 'modelContext', { configurable: true, value: { registerTool } });
  onTestFinished(() => void Reflect.deleteProperty(document, 'modelContext'));
  const call = (name: string, input = {}): Reply => {
    const tool = tools.get(name);
    if (!tool) throw new Error(`${name} is registered`);
    const { content, isError } = tool.execute(input, { signal: new AbortController().signal }) as {
      content: { type: string; text: string; data?: string }[];
      isError: boolean;
    };
    return { isError, image: content.at(-2)?.data, answer: JSON.parse(content.at(-1)?.text ?? '') };
  };
  const bottomLayer = () => call('get_project').answer.images?.[0]?.layers[0]?.id;
  const everything = () => [
    call('get_project'),
    call('get_pixels', { layer: bottomLayer(), x: 0, y: 0, width: 32, height: 32 }),
    call('preview_image'),
  ];
  return { tools, signals, call, everything };
}

function revisionOf({ answer }: Reply) {
  return String(answer.revision);
}

it('REQ-016 previews committed pixels while a stroke is being drawn', async () => {
  const { everything } = agent();
  const { canvas, draw } = await workspace();
  const before = everything();
  const point = { pointerId: 1, button: 0, clientX: 15, clientY: 25 };
  fireEvent.pointerDown(canvas, point);
  const drawn = draw.mock.calls.length;
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ data: new Uint8ClampedArray([24, 24, 24, 255]) }),
    0,
    0,
  );
  expect(everything()).toEqual(before);
  expect(draw).toHaveBeenCalledTimes(drawn);
  fireEvent.pointerUp(canvas, point);
  const after = everything();
  for (const [index, reply] of after.entries()) expect(reply).not.toEqual(before[index]);
  expect(after[1].answer.rows).toContain(`01${'00'.repeat(31)}`);
});

it('REQ-016 leaves a floating selection out of the answers and still commits it afterwards', async () => {
  const { everything } = agent();
  const { canvas } = await workspace();
  dot(canvas, 0);
  const before = everything();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Flip horizontal'));
  expect(everything()).toEqual(before);
  expect(screen.getByLabelText('Selection')).toBeDefined();
  fireEvent.keyDown(document, { key: 'Enter' });
  expect(everything()[1].answer.rows).toContain(`${'00'.repeat(31)}01`);
});

it('REQ-013 reading changes neither the history, the revision nor the saved state', async () => {
  const { everything } = agent();
  const { canvas } = await workspace();
  dot(canvas, 0);
  dot(canvas, 1);
  fireEvent.click(button('Undo'));
  await saved();
  const put = vi.spyOn(IDBObjectStore.prototype, 'put');
  const first = everything();
  expect(everything()).toEqual(first);
  expect(first[0].answer).toMatchObject({
    can_undo: true,
    can_redo: true,
    revision: expect.stringMatching(/-3$/),
  });
  expect(warnsOnClose()).toBe(false);
  expect(button('Redo')).toHaveProperty('disabled', false);
  expect(put).not.toHaveBeenCalled();
});

it('REQ-013 reads the project opened last through the tools registered once, and tells every revision apart', async () => {
  const { tools, call } = agent();
  await workspace();
  manage();
  const registered = [...tools.values()];
  const replies = [call('get_project')];
  const replaced = async () => {
    await screen.findByRole('button', { name: 'Replace' });
    await confirm('Replace');
    replies.push(call('get_project'));
  };
  const source = projectWithImage('From JSON', 3, 1, new Uint8Array(4));
  const [json, png] = [new Uint8Array(source.json()), new Uint8Array(source.png(source.images()[0], 0))];
  source.free();

  await startProject();
  fillField('Name', 'New one');
  fireEvent.click(button('Create'));
  await replaced();
  chooseMenuItem('Open…');
  fireEvent.change(screen.getByLabelText('Project JSON'), { target: { files: [new File([json], 'a.json')] } });
  await replaced();
  chooseMenuItem('Import PNG…');
  fireEvent.change(screen.getByLabelText('Project PNG'), { target: { files: [new File([png], 'From PNG.png')] } });
  fireEvent.click(await screen.findByRole('button', { name: 'Open as new project…' }));
  await replaced();
  expect([...tools.values()]).toEqual(registered);

  await saved();
  cleanup();
  render(<Page />);
  await openImage();
  replies.push(call('get_project'));

  expect(replies.map(({ answer }) => answer.name)).toEqual([
    'Untitled',
    'New one',
    'From JSON',
    'From PNG',
    'From PNG',
  ]);
  expect(replies.map(revisionOf)).toEqual(replies.map(() => expect.stringMatching(/^[0-9a-f]{8}-0$/)));
  expect(new Set(replies.map(revisionOf)).size).toBe(replies.length);
});

it('REQ-013 keeps reading the open project while another file is read, refused or cancelled', async () => {
  const { everything } = agent();
  const { canvas } = await workspace();
  dot(canvas, 0);
  manage();
  const before = everything();
  const choose = (label: string, file: File) => {
    fireEvent.change(screen.getByLabelText(label), { target: { files: [file] } });
    expect(everything()).toEqual(before);
  };
  chooseMenuItem('Open…');
  choose('Project JSON', new File(['{'], 'bad.json'));
  await screen.findByRole('alert');
  expect(everything()).toEqual(before);
  chooseMenuItem('Import PNG…');
  choose('Project PNG', new File([], 'bad.png'));
  expect((await screen.findByText(/corrupt/)).textContent).toBeDefined();
  expect(everything()).toEqual(before);
  choose('Project JSON', new File([projectNamed('Other')], 'good.json'));
  await screen.findByRole('button', { name: 'Replace' });
  expect(everything()).toEqual(before);
  fireEvent.click(button('Cancel'));
  expect(everything()).toEqual(before);
});

it('REQ-013 answers NoProject while one project takes the place of another and after the page has gone', async () => {
  const { call, everything, signals } = agent();
  await workspace();
  manage();
  const during: unknown[] = [];
  let confirmed = false;
  const { name, free } = core.WasmEditor.prototype;
  vi.spyOn(core.WasmEditor.prototype, 'name').mockImplementation(function (this: core.WasmEditor) {
    const own = name.call(this);
    if (confirmed && own === 'Next' && during.length === 0) during.push(...everything());
    return own;
  });
  vi.spyOn(core.WasmEditor.prototype, 'free').mockImplementation(function (this: core.WasmEditor) {
    during.push(call('get_project'));
    free.call(this);
  });
  await startProject();
  fillField('Name', 'Next');
  fireEvent.click(button('Create'));
  expect(call('get_project').answer.name).toBe('Untitled');
  confirmed = true;
  await confirm('Replace');
  const refused = { isError: true, answer: { error: 'NoProject', message: expect.any(String) } };
  expect(during).toEqual([refused, refused, refused, refused]);
  expect(call('get_project').answer.name).toBe('Next');
  expect(signals.map((signal) => signal.aborted)).toEqual(READING_TOOLS.map(() => false));
  cleanup();
  expect(signals.map((signal) => signal.aborted)).toEqual(READING_TOOLS.map(() => true));
  expect(call('get_project')).toEqual(refused);
});

it('REQ-013 and REQ-014 lets chiyogami-mcp read and edit through the bridge, and offers only reading through WebMCP', async () => {
  const connect = vi.spyOn(bridge, 'connectBridge').mockReturnValue(() => {});
  const { tools, call } = agent();
  await workspace();
  chooseMenuItem('Connect…');
  fireEvent.change(screen.getByLabelText('Connection code'), { target: { value: '1-f00d' } });
  fireEvent.click(button('Connect'));
  const run = async (name: string, input: string) => {
    const answering = connect.mock.calls[0]?.[1](name, input, new AbortController().signal);
    const { content = [], isError } = (await act(async () => answering)) ?? {};
    return { isError, image: content.at(-2)?.data, answer: JSON.parse(content.at(-1)?.text ?? '') };
  };
  expect(await run('preview_image', '{}')).toEqual(call('preview_image'));
  const { answer } = call('get_project');
  const fill = (seed: string) =>
    run(
      'flood_fill',
      `{"layer":"${answer.images?.[0]?.layers[0]?.id}","at":${seed},"color":1,"expected_revision":"${answer.revision}"}`,
    );
  expect(await fill('[2.0,0]')).toMatchObject({ isError: true, answer: { error: 'InvalidInput' } });
  expect(await run('preview_image', '{"scale":2.0}')).toMatchObject({
    isError: true,
    answer: { error: 'InvalidInput' },
  });
  expect(call('preview_image', { scale: 2.0 }).isError).toBe(false);
  expect(await fill('[2,0]')).toMatchObject({ isError: false, answer: { can_undo: true } });
  expect(button('Undo')).toHaveProperty('disabled', false);
  expect([...tools.keys()]).toEqual(READING_TOOLS);
});

async function connectedTown() {
  const connect = vi.spyOn(bridge, 'connectBridge').mockReturnValue(() => {});
  await openTown(TOWN_WITH_MAP);
  chooseMenuItem('Connect…');
  fireEvent.change(screen.getByLabelText('Connection code'), { target: { value: '1-f00d' } });
  fireEvent.click(button('Connect'));
  act(() => connect.mock.calls[0]?.[2].onOpen());
  return async (name: string, input: object) => {
    const answer = await connect.mock.calls[0]?.[1](name, JSON.stringify(input), new AbortController().signal);
    return JSON.parse(answer?.content.at(-1)?.text ?? '');
  };
}

it('REQ-012 and REQ-028 shows a project from chiyogami-mcp before it answers, and closes the dialog of what it replaced', async () => {
  const run = await connectedTown();
  chooseMenuItem('Rename…', cardNode('Tree'));
  const [replaced, read] = await act(async () => [
    await run('replace_project', { project: PROJECT_WITH_UUIDS.replace('Image 1', 'Sword') }),
    await run('get_project', {}),
  ]);
  expect([replaced.name, read]).toEqual(['Star', replaced]);
  expect([shownProject(), cardNames(), screen.queryByRole('dialog'), screen.queryByRole('alert')]).toEqual([
    'Star',
    ['Sword'],
    null,
    null,
  ]);
  await saved();
});

it.each([
  ['Add image', () => chooseMenuItem('Add Image…')],
  ['Add map', () => chooseMenuItem('Add Map…')],
  ['Rename project', () => chooseMenuItem('Rename…')],
  ['Import PNG', () => importPng('sprite.png')],
  ['Replace project', () => chooseJson(PROJECT_WITH_UUIDS)],
])('REQ-028 closes %s, which belongs to the project that chiyogami-mcp replaced', async (title, open) => {
  const run = await connectedTown();
  open();
  await screen.findByRole('dialog', { name: title });
  await act(() => run('replace_project', { project: projectNamed('Moon') }));
  expect([shownProject(), screen.queryByRole('dialog'), screen.queryByRole('alert')]).toEqual(['Moon', null, null]);
  await saved();
});

it('REQ-028 keeps the name of a new project being typed while chiyogami-mcp replaces the open one', async () => {
  const run = await connectedTown();
  chooseMenuItem('New…');
  fillField('Name', 'Mine');
  await act(() => run('replace_project', { project: projectNamed('Moon') }));
  fireEvent.click(openDialog().getByRole('button', { name: 'Create' }));
  expect(openDialogText()).toMatch(/MoonNew projectMine/);
  await confirm('Replace');
  expect(shownProject()).toBe('Mine');
});

it.each([
  ['Add image', () => chooseMenuItem('Add Image…')],
  ['Add to this project', () => importPng('sprite.png')],
  ['Replace', () => chooseJson(PROJECT_WITH_UUIDS)],
])('REQ-028 refuses %s that waits while chiyogami-mcp replaces its project, and says so', async (action, open) => {
  const run = await connectedTown();
  open();
  await screen.findByRole('button', { name: action });
  await act(async () => {
    const replacing = run('replace_project', { project: projectNamed('Moon') });
    fireEvent.click(openDialog().getByRole('button', { name: action }));
    await replacing;
  });
  expect((await screen.findByRole('alert')).textContent).toBe('another project was saved in the place of this one');
  expect([shownProject(), screen.queryByRole('dialog'), cardNames()]).toEqual(['Moon', null, ['Image ']]);
  await saved();
});

it('REQ-028 keeps drawing and its history while a connection opens, fails and is tried again', async () => {
  const connect = vi.spyOn(bridge, 'connectBridge').mockReturnValue(() => {});
  const { call } = agent();
  const { canvas } = await workspace();
  const enter = () => {
    if (!screen.queryByRole('dialog', { name: 'Connect to MCP' })) chooseMenuItem('Connect…');
    fireEvent.change(screen.getByLabelText('Connection code'), { target: { value: '1-f00d' } });
    fireEvent.click(button('Connect'));
    return connect.mock.calls.at(-1)?.[2];
  };
  dot(canvas, 0);
  const point = { pointerId: 1, button: 0, clientX: 25, clientY: 25 };
  fireEvent.pointerDown(canvas, point);
  const failing = enter();
  act(() => failing?.onClose());
  expect(within(screen.getByRole('dialog')).getByRole('alert')).toBeDefined();
  act(() => enter()?.onOpen());
  fireEvent.pointerUp(canvas, point);
  expect(screen.queryByRole('alert')).toBeNull();
  for (const name of ['Undo', 'Undo', 'Redo', 'Redo']) fireEvent.click(button(name));
  await saved();
  expect(revisionOf(call('get_project'))).toMatch(/-6$/);
});

it.each(['Undo', 'Redo'])(
  'REQ-008 cancels the active stroke on %s without stepping history or resuming it',
  async (action) => {
    const { canvas, draw } = await workspace();
    for (const clientX of [15, 25]) {
      const point = { pointerId: 1, clientX, clientY: 25, button: 0 };
      fireEvent.pointerDown(canvas, point);
      fireEvent.pointerUp(canvas, point);
    }
    fireEvent.click(button('Undo'));
    const start = { pointerId: 2, clientX: 35, clientY: 25, button: 0 };
    fireEvent.pointerDown(canvas, start);
    fireEvent.pointerMove(canvas, { ...start, clientX: 45 });
    fireEvent.click(button(action));
    fireEvent.pointerMove(canvas, { ...start, clientX: 55 });
    fireEvent.pointerUp(canvas, { ...start, clientX: 65 });
    expect(screen.queryByRole('alert')).toBeNull();
    expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(8) }), 2, 0);
    expect(button('Undo').hasAttribute('disabled')).toBe(false);
    expect(button('Redo').hasAttribute('disabled')).toBe(false);
    fireEvent.click(button('Undo'));
    expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 0, 0);
  },
);

it.each(['move', 'release'])('REQ-008 keeps earlier pixels when a %s exceeds the visit budget', async (phase) => {
  const { canvas, draw } = await workspace();
  const start = { pointerId: 1, clientX: 15, clientY: 25, button: 0 };
  fireEvent.pointerDown(canvas, start);
  fireEvent.pointerMove(canvas, { ...start, clientX: 25 });
  const outside = { ...start, clientX: 100_000_015 };
  if (phase === 'move') {
    fireEvent.pointerMove(canvas, outside);
    expect(screen.getByRole('alert').textContent).toMatch(/resource limit/);
    expect(draw).toHaveBeenLastCalledWith(
      expect.objectContaining({ data: new Uint8ClampedArray([24, 24, 24, 255]) }),
      1,
      0,
    );
    fireEvent.pointerMove(canvas, { ...start, clientX: 35 });
  }
  fireEvent.pointerUp(canvas, outside);
  expect(screen.getByRole('alert').textContent).toMatch(/resource limit/);
  expect(button('Undo').hasAttribute('disabled')).toBe(false);
  fireEvent.click(button('Undo'));
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ data: new Uint8ClampedArray(phase === 'move' ? 12 : 8) }),
    0,
    0,
  );
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
});

it('REQ-008 ignores the right button and lets Undo cancel the first stroke before any history exists', async () => {
  const { canvas, draw } = await workspace();
  const start = { pointerId: 1, clientX: 15, clientY: 25, button: 0 };
  fireEvent.pointerDown(canvas, { ...start, button: 2 });
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
  fireEvent.pointerDown(canvas, start);
  expect(button('Undo').hasAttribute('disabled')).toBe(false);
  fireEvent.click(button('Undo'));
  fireEvent.pointerUp(canvas, start);
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 0, 0);
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
});

function layOut(canvas: HTMLElement) {
  const frame = screen.getByRole('region', { name: 'Viewport' });
  const box = new DOMRect(40.25, 60.5, 640, 576);
  vi.spyOn(frame, 'getBoundingClientRect').mockImplementation(() => DOMRect.fromRect(box));
  vi.spyOn(canvas, 'getBoundingClientRect').mockImplementation(() => {
    const [width, height] = [parseFloat(canvas.style.width), parseFloat(canvas.style.height)];
    return new DOMRect(
      box.left + (box.width - width) / 2 + parseFloat(canvas.style.left),
      box.top + (box.height - height) / 2 + parseFloat(canvas.style.top),
      width,
      height,
    );
  });
  resizeViewport();
  return { frame, box };
}

async function viewport() {
  const { canvas, draw } = await workspace();
  return { canvas, draw, ...layOut(canvas) };
}

it('REQ-009 paints the same pixel after cursor zoom and pan', async () => {
  vi.stubGlobal('devicePixelRatio', 1.25);
  const { canvas, draw } = await viewport();
  const point = { clientX: 610.25, clientY: 598.5, pointerId: 1 };
  fireEvent.pointerDown(canvas, { ...point, button: 0 });
  fireEvent.pointerUp(canvas, point);
  expect(draw).toHaveBeenLastCalledWith(expect.anything(), 31, 31);
  expect(fireEvent.wheel(canvas, { ...point, ctrlKey: true, deltaY: -100 })).toBe(false);
  expect(canvas.style.width).toBe('768px');
  fireEvent.pointerDown(canvas, { ...point, button: 1 });
  const end = { ...point, clientX: 510.25, clientY: 498.5 };
  fireEvent.pointerUp(canvas, end);
  fireEvent.click(button('Color 2'));
  fireEvent.pointerDown(canvas, { ...end, button: 0 });
  fireEvent.pointerUp(canvas, end);
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4).fill(255) }), 31, 31);
});

it('REQ-009 shows coordinates only inside the image after scrolling and layout changes', async () => {
  const { frame, canvas, box } = await viewport();
  const position = screen.getByLabelText('Pixel');
  expect(screen.getByLabelText('Zoom').textContent).toBe('16×');
  fireEvent.pointerMove(frame, { clientX: 104.25, clientY: 92.5 });
  expect(position.textContent).toBe('0, 0');
  box.x -= 10.5;
  box.y -= 24.75;
  fireEvent.pointerMove(canvas, { clientX: 605.74, clientY: 579.74 });
  expect(position.textContent).toBe('31, 31');
  fireEvent.pointerMove(frame, { clientX: 605.75, clientY: 579.75 });
  expect(position.textContent).toBe('');
  fireEvent.pointerMove(canvas, { clientX: 120, clientY: 120 });
  fireEvent.pointerLeave(frame);
  expect(position.textContent).toBe('');
});

it('REQ-009 zooms about the viewport center by key and keeps the grid off the bitmap', async () => {
  const { frame, canvas, draw } = await viewport();
  const zoom = screen.getByLabelText('Zoom');
  const center = { clientX: 360.25, clientY: 348.5 };
  fireEvent.wheel(frame, { ...center, clientX: 392.25, metaKey: true, deltaY: -1 });
  fireEvent.pointerMove(frame, center);
  expect(screen.getByLabelText('Pixel').textContent).toBe('16, 16');
  expect(zoom.textContent).toBe('24×');
  fireEvent.keyDown(document, { key: '+' });
  expect(zoom.textContent).toBe('32×');
  expect(screen.getByLabelText('Pixel').textContent).toBe('16, 16');
  expect(frame.querySelector('.pixel-grid')).not.toBeNull();
  fireEvent.keyDown(document, { key: '-' });
  expect(zoom.textContent).toBe('24×');
  fireEvent.keyDown(document, { key: '1' });
  expect(zoom.textContent).toBe('1×');
  expect(screen.getByLabelText('Pixel').textContent).toBe('16, 16');
  expect(frame.querySelector('.pixel-grid')).toBeNull();
  expect(canvas.getAttribute('width')).toBe('32');
  expect(draw).toHaveBeenCalledTimes(1);
});

it('REQ-009 zooms by the buttons as by the keys, about the viewport center, and gives the focus back', async () => {
  const { frame, canvas } = await viewport();
  fireEvent.pointerDown(canvas, { clientX: 280, clientY: 300, pointerId: 2, button: 1 });
  fireEvent.pointerUp(canvas, { clientX: 310, clientY: 280, pointerId: 2 });
  const view = () => [screen.getByLabelText('Zoom').textContent, canvas.style.left, canvas.style.top];
  const start = view();
  fireEvent.keyDown(document, { key: '+' });
  const enlarged = view();
  fireEvent.keyDown(document, { key: '-' });
  expect(view()).toEqual(start);
  fireEvent.click(button('Zoom in'), { detail: 1 });
  expect(view()).toEqual(enlarged);
  expect(enlarged[0]).toBe('24×');
  expect(document.activeElement).toBe(frame);
  fireEvent.click(button('Zoom out'), { detail: 1 });
  expect(view()).toEqual(start);
  expect([button('Zoom out').title, button('Zoom in').title]).toEqual(['Zoom out (-)', 'Zoom in (+)']);
});

it('REQ-009 disables the zoom buttons at the smallest and the largest zoom', async () => {
  await viewport();
  expect(zoomEnds()).toEqual([false, false]);
  fireEvent.keyDown(document, { key: '1' });
  expect(zoomEnds()).toEqual([true, false]);
  for (let step = 0; step < 11; step++) fireEvent.click(button('Zoom in'));
  expect([screen.getByLabelText('Zoom').textContent, ...zoomEnds()]).toEqual(['64×', false, true]);
});

it.each([
  ['the button', () => fireEvent.click(button('Reset'), { detail: 1 })],
  ['the key 0', () => fireEvent.keyDown(document, { key: '0' })],
])('REQ-009 returns to the zoom and place of opening by %s', async (_name, reset) => {
  const { frame, canvas, box } = await viewport();
  box.height = 435;
  resizeViewport();
  for (let step = 0; step < 2; step++) fireEvent.keyDown(document, { key: '+' });
  fireEvent.wheel(frame, { deltaX: 30, deltaY: 40 });
  expect(placeOf(canvas)).toEqual(['24×', '-30px', '-40px']);
  reset();
  expect(placeOf(canvas)).toEqual(['12×', '0px', '0px']);
  expect(button('Reset').title).toBe('Reset (0)');
});

it.each([
  ['down', { deltaY: 50 }, ['0px', '-50px']],
  ['sideways with Shift', { deltaY: 50, shiftKey: true }, ['-50px', '0px']],
  ['sideways with Shift when the browser turns the axis itself', { deltaX: 50, shiftKey: true }, ['-50px', '0px']],
  ['both ways on a trackpad', { deltaX: -20, deltaY: 30 }, ['20px', '-30px']],
])('REQ-009 pans %s by the wheel at the same zoom', async (_name, wheel, place) => {
  const { frame, canvas } = await viewport();
  fireEvent.keyDown(document, { key: '+' });
  expect(fireEvent.wheel(frame, wheel)).toBe(false);
  expect(placeOf(canvas)).toEqual(['24×', ...place]);
});

it('REQ-009 leaves a picture seen whole in place by the wheel and stops a larger one at its edges', async () => {
  const { frame, canvas } = await viewport();
  expect(fireEvent.wheel(frame, { deltaX: 500, deltaY: 500 })).toBe(false);
  expect(placeOf(canvas)).toEqual(['16×', '0px', '0px']);
  expect(scrollbar('horizontal').childElementCount + scrollbar('vertical').childElementCount).toBe(0);
  fireEvent.keyDown(document, { key: '+' });
  fireEvent.wheel(frame, { deltaX: 500, deltaY: 500 });
  expect(placeOf(canvas)).toEqual(['24×', '-64px', '-96px']);
  fireEvent.wheel(frame, { deltaX: -500, deltaY: -500 });
  expect(placeOf(canvas)).toEqual(['24×', '64px', '96px']);
});

it('REQ-009 only brings a picture dragged into the margin back by the wheel', async () => {
  const { frame, canvas } = await viewport();
  fireEvent.keyDown(document, { key: '+' });
  fireEvent.pointerDown(canvas, { clientX: 280, clientY: 300, pointerId: 2, button: 1 });
  fireEvent.pointerUp(canvas, { clientX: 480, clientY: 500, pointerId: 2 });
  expect(placeOf(canvas)).toEqual(['24×', '200px', '200px']);
  fireEvent.wheel(frame, { deltaX: -50, deltaY: -50 });
  expect(placeOf(canvas)).toEqual(['24×', '200px', '200px']);
  fireEvent.wheel(frame, { deltaX: 50, deltaY: 30 });
  expect(placeOf(canvas)).toEqual(['24×', '150px', '170px']);
});

it('REQ-009 adds up the wheel turns that arrive before the page is drawn again', async () => {
  const { frame, canvas } = await viewport();
  fireEvent.keyDown(document, { key: '+' });
  act(() => {
    for (const deltaY of [10, 20]) frame.dispatchEvent(new WheelEvent('wheel', { deltaY, cancelable: true }));
  });
  expect(placeOf(canvas)).toEqual(['24×', '0px', '-30px']);
});

it('REQ-009 shows a thumb only while a part of the picture is hidden along its axis', async () => {
  const { frame, canvas } = await viewport();
  const range = (axis: string) => {
    const bar = scrollbar(axis);
    return [bar.ariaOrientation, bar.ariaValueMin, bar.ariaValueNow, bar.ariaValueMax, bar.childElementCount];
  };
  expect(range('horizontal')).toEqual(['horizontal', '0', '0', '0', 0]);
  expect(range('vertical')).toEqual(['vertical', '0', '0', '0', 0]);
  fireEvent.pointerDown(canvas, { clientX: 280, clientY: 300, pointerId: 2, button: 1 });
  fireEvent.pointerUp(canvas, { clientX: 280, clientY: 258, pointerId: 2 });
  expect(range('horizontal')).toEqual(['horizontal', '0', '0', '0', 0]);
  expect(range('vertical')).toEqual(['vertical', '0', '10', '10', 1]);
  fireEvent.keyDown(document, { key: '0' });
  fireEvent.keyDown(document, { key: '+' });
  expect(range('horizontal')).toEqual(['horizontal', '0', '64', '128', 1]);
  expect(range('vertical')).toEqual(['vertical', '0', '96', '192', 1]);
  expect(scrollbar('vertical').getAttribute('aria-controls')).toBe(frame.id);
});

it('REQ-009 pans along one axis by dragging a thumb and stops zoom and drawing meanwhile', async () => {
  const { canvas, draw } = await viewport();
  for (let step = 0; step < 2; step++) fireEvent.keyDown(document, { key: '+' });
  const [across, down] = [scrollbar('horizontal'), scrollbar('vertical')];
  const start = { pointerId: 1, button: 0, clientX: 200, clientY: 200 };
  fireEvent.pointerDown(across, start);
  expect(placeOf(canvas)).toEqual(['32×', '0px', '0px']);
  fireEvent.pointerMove(across, { ...start, clientX: 250, clientY: 900 });
  expect(placeOf(canvas)).toEqual(['32×', '-80px', '0px']);
  fireEvent.keyDown(document, { key: '-' });
  fireEvent.keyDown(document, { key: '0' });
  fireEvent.click(button('Reset'));
  fireEvent.wheel(canvas, { deltaY: 50 });
  fireEvent.pointerDown(canvas, { pointerId: 2, button: 0, clientX: 300, clientY: 300 });
  expect(placeOf(canvas)).toEqual(['32×', '-80px', '0px']);
  fireEvent.pointerUp(across, { ...start, clientX: 150 });
  fireEvent.pointerMove(across, { ...start, clientX: 200 });
  expect(placeOf(canvas)).toEqual(['32×', '80px', '0px']);
  fireEvent.pointerDown(down, start);
  fireEvent.pointerUp(down, { ...start, clientY: 209 });
  expect(placeOf(canvas)).toEqual(['32×', '80px', '-16px']);
  expect(draw).toHaveBeenCalledTimes(1);
});

it('REQ-009 leaves the scrollbar alone during a stroke, for another button and without a thumb', async () => {
  const { canvas } = await viewport();
  const press = { pointerId: 2, button: 0, clientX: 600, clientY: 500 };
  fireEvent.pointerDown(scrollbar('horizontal'), press);
  fireEvent.pointerUp(scrollbar('horizontal'), press);
  expect(placeOf(canvas)).toEqual(['16×', '0px', '0px']);
  fireEvent.keyDown(document, { key: '+' });
  fireEvent.pointerDown(scrollbar('horizontal'), { ...press, button: 2 });
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 300, clientY: 300 });
  fireEvent.pointerDown(scrollbar('horizontal'), press);
  fireEvent.pointerMove(scrollbar('horizontal'), { ...press, clientX: 10 });
  expect(placeOf(canvas)).toEqual(['24×', '0px', '0px']);
});

it('REQ-009 lets go of the thumb when the viewport changes its size and takes hold of it again by a press', async () => {
  const { canvas, box } = await viewport();
  for (let step = 0; step < 3; step++) fireEvent.keyDown(document, { key: '+' });
  const bar = scrollbar('horizontal');
  const press = { pointerId: 1, button: 0, clientX: 320, clientY: 5 };
  fireEvent.pointerDown(bar, press);
  box.width = 960;
  resizeViewport();
  fireEvent.pointerMove(bar, { ...press, clientX: 9999 });
  fireEvent.pointerUp(bar, { ...press, clientX: 9999 });
  expect(placeOf(canvas)).toEqual(['48×', '0px', '0px']);
  fireEvent.pointerDown(bar, { ...press, clientX: 480 });
  fireEvent.pointerMove(bar, { ...press, clientX: 9999 });
  expect(placeOf(canvas)).toEqual(['48×', '-288px', '0px']);
});

it('REQ-004 and REQ-009 keep the floating pixels and the history while a scrollbar is dragged', async () => {
  const { canvas } = await viewport();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Rotate'));
  fireEvent.keyDown(document, { key: '+' });
  const bar = scrollbar('horizontal');
  const press = { pointerId: 1, button: 0, clientX: 639, clientY: 5 };
  fireEvent.pointerDown(bar, press);
  expect(placeOf(canvas)).toEqual(['24×', '-64px', '0px']);
  fireEvent.lostPointerCapture(bar, press);
  fireEvent.pointerMove(bar, { ...press, clientX: 0 });
  expect(placeOf(canvas)).toEqual(['24×', '-64px', '0px']);
  fireEvent.keyDown(document, { key: 'ArrowRight' });
  expect(selectionPosition()).toEqual(['24px', '0px']);
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
});

it('REQ-009 bounds Space panning and draws again once Space is released or the window loses focus', async () => {
  const { frame, canvas, draw } = await viewport();
  const start = { clientX: 280, clientY: 300, pointerId: 2, button: 0 };
  expect(fireEvent.keyDown(document, { key: ' ' })).toBe(false);
  fireEvent.pointerDown(canvas, start);
  fireEvent.pointerMove(canvas, { ...start, clientX: -3000, clientY: 5000 });
  fireEvent.pointerUp(canvas, { ...start, clientX: -3000, clientY: 5000 });
  expect(canvas.getBoundingClientRect().right).toBeGreaterThan(frame.getBoundingClientRect().left);
  expect(canvas.getBoundingClientRect().top).toBeLessThan(frame.getBoundingClientRect().bottom);
  expect(parseFloat(canvas.style.left)).toBeLessThan(-250);
  expect(draw).toHaveBeenCalledTimes(1);
  fireEvent.blur(window);
  const corner = { ...start, clientX: 41, clientY: 635 };
  fireEvent.pointerDown(canvas, corner);
  fireEvent.pointerUp(canvas, corner);
  expect(draw).toHaveBeenLastCalledWith(expect.anything(), 31, 0);
  fireEvent.keyDown(document, { key: ' ' });
  fireEvent.keyUp(document, { key: ' ' });
  fireEvent.pointerDown(canvas, { ...corner, clientX: 57 - 32 });
  expect(draw).toHaveBeenLastCalledWith(expect.anything(), 30, 0);
});

it('REQ-009 selects tools by their displayed shortcuts and navigates history with Ctrl or Meta', async () => {
  const { canvas, draw } = await viewport();
  for (const [name, key, shiftKey] of [
    ['Line', 'l', false],
    ['Rectangle', 'u', false],
    ['Fill', 'B', true],
    ['Eraser', 'E', true],
    ['Pencil', 'n', false],
  ] as const) {
    expect(fireEvent.keyDown(document, { key, shiftKey })).toBe(false);
    expect(button(name).getAttribute('aria-pressed')).toBe('true');
    expect(button(name).title).toBe(`${name} (${shiftKey ? 'Shift+' : ''}${key.toUpperCase()})`);
  }
  const start = { clientX: 105, clientY: 93, pointerId: 1, button: 0 };
  fireEvent.pointerDown(canvas, start);
  fireEvent.pointerUp(canvas, start);
  for (const metaKey of [false, true]) {
    const modifier = { metaKey, ctrlKey: !metaKey };
    fireEvent.keyDown(document, { ...modifier, key: 'z' });
    expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 0, 0);
    fireEvent.keyDown(document, { ...modifier, key: metaKey ? 'Z' : 'y', shiftKey: metaKey });
    expect(draw).toHaveBeenLastCalledWith(
      expect.objectContaining({ data: new Uint8ClampedArray([24, 24, 24, 255]) }),
      0,
      0,
    );
  }
});

it('REQ-009 leaves typing, composition and native button Space activation alone', async () => {
  const { canvas } = await viewport();
  fireEvent.keyDown(document, { key: '+' });
  const bar = scrollbar('horizontal');
  chooseMenuItem('Connect…');
  const input = screen.getByRole('textbox', { name: 'Connection code' });
  const point = { pointerId: 2, button: 1, clientX: 200, clientY: 300 };
  function checkPanBlocked() {
    fireEvent.pointerDown(canvas, point);
    fireEvent.pointerUp(canvas, { ...point, clientX: 240 });
    fireEvent.pointerDown(bar, { ...point, button: 0, clientX: 639 });
    fireEvent.pointerUp(bar, { ...point, button: 0, clientX: 639 });
    expect(canvas.style.left).toBe('0px');
  }
  input.focus();
  expect(fireEvent.keyDown(input, { key: 'l' })).toBe(true);
  expect(fireEvent.keyDown(input, { key: 'z', ctrlKey: true })).toBe(true);
  fireEvent.wheel(canvas, { ctrlKey: true, deltaY: -1 });
  expect(screen.getByLabelText('Zoom').textContent).toBe('24×');
  checkPanBlocked();
  fireEvent.click(button('Cancel'));
  fireEvent.compositionStart(document);
  checkPanBlocked();
  fireEvent.compositionEnd(document);
  expect(fireEvent.keyDown(document, { key: 'u', isComposing: true })).toBe(true);
  button('Line').focus();
  expect(fireEvent.keyDown(button('Line'), { key: ' ' })).toBe(true);
  expect(button('Pencil').getAttribute('aria-pressed')).toBe('true');
});

it('REQ-009 ignores navigation and tool switches during a stroke while Ctrl+Z cancels it', async () => {
  const { canvas, draw } = await viewport();
  const point = { clientX: 110, clientY: 99, pointerId: 1, button: 0 };
  fireEvent.pointerDown(canvas, point);
  fireEvent.keyDown(document, { key: 'l' });
  fireEvent.keyDown(document, { key: ' ' });
  fireEvent.keyDown(document, { key: '+' });
  expect(fireEvent.wheel(canvas, { ...point, ctrlKey: true, deltaY: -1 })).toBe(false);
  fireEvent.pointerDown(canvas, { ...point, pointerId: 2, button: 1 });
  fireEvent.pointerMove(canvas, { ...point, clientX: 126 });
  expect(button('Pencil').getAttribute('aria-pressed')).toBe('true');
  expect(screen.getByLabelText('Zoom').textContent).toBe('16×');
  fireEvent.keyDown(document, { key: 'z', ctrlKey: true });
  fireEvent.pointerUp(canvas, point);
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(8) }), 0, 0);
  expect(screen.queryByRole('alert')).toBeNull();
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
});

it('REQ-009 keeps a panned canvas reachable when the window shrinks', async () => {
  const { canvas, frame, box } = await viewport();
  expect(fireEvent.mouseDown(canvas, { button: 1 })).toBe(false);
  fireEvent.pointerDown(canvas, { clientX: 200, clientY: 200, button: 1, pointerId: 7 });
  fireEvent.pointerUp(canvas, { clientX: 3000, clientY: 200, pointerId: 7 });
  box.width = 180;
  resizeViewport();
  expect(canvas.getBoundingClientRect().left).toBeLessThan(frame.getBoundingClientRect().right);
});

it.each(['Line', 'Color 2'])('REQ-009 pans without painting after a pointer click on %s', async (name) => {
  const { canvas, draw } = await viewport();
  const control = button(name);
  if (name === 'Line') control.focus();
  else button('MCP').focus();
  fireEvent.click(control, { detail: 1 });
  expect(fireEvent.keyDown(document.activeElement ?? document, { key: ' ' })).toBe(false);
  const start = { pointerId: 1, button: 0, clientX: 150, clientY: 200 };
  fireEvent.pointerDown(canvas, start);
  fireEvent.pointerUp(canvas, { ...start, clientX: 190 });
  fireEvent.keyUp(document, { key: ' ' });
  expect(canvas.style.left).toBe('40px');
  expect(draw).toHaveBeenCalledTimes(1);
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
  control.focus();
  fireEvent.click(control, { detail: 0 });
  expect(document.activeElement).toBe(control);
  expect(fireEvent.keyDown(control, { key: ' ' })).toBe(true);
});

it('REQ-010 draws on the newly selected layer and hides only its pixels', async () => {
  const { canvas, draw } = await workspace();
  fireEvent.click(button('Add layer'));
  expect(button('Layer 2').getAttribute('aria-pressed')).toBe('true');
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 15, clientY: 25 });
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ data: new Uint8ClampedArray([24, 24, 24, 255]) }),
    0,
    0,
  );
  fireEvent.click(button('Visible — Layer 2'));
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4096) }), 0, 0);
  fireEvent.pointerDown(canvas, { pointerId: 2, clientX: 15, clientY: 25, button: 0 });
  expect(screen.getByRole('alert').textContent).toMatch(/hidden/);
});

it('REQ-010 keeps selection through reordering and picks the nearest lower surviving layer after deletion', async () => {
  await workspace();
  const selected = (name: string) => expect(button(name).getAttribute('aria-pressed')).toBe('true');
  const moves = () => ['Move up', 'Move down'].map((name) => !button(name).matches(':disabled'));
  fireEvent.click(button('Add layer'));
  fireEvent.click(button('Layer 1'));
  fireEvent.click(button('Add layer'));
  expect(layerOrder()).toEqual(['Layer 2', 'Layer 3', 'Layer 1']);
  fireEvent.click(button('Move up'));
  selected('Layer 3');
  expect(layerOrder()).toEqual(['Layer 3', 'Layer 2', 'Layer 1']);
  fireEvent.click(button('Undo'));
  selected('Layer 3');
  fireEvent.click(button('Redo'));
  selected('Layer 3');
  expect(moves()).toEqual([false, true]);
  fireEvent.click(button('Move down'));
  expect(moves()).toEqual([true, true]);
  await deleteLayer('Layer 3');
  selected('Layer 1');
  expect(moves()).toEqual([true, false]);
  await deleteLayer('Layer 1');
  selected('Layer 2');
  expect(moves()).toEqual([false, false]);
  fireEvent.click(button('Undo'));
  fireEvent.click(button('Layer 1'));
  fireEvent.click(button('Redo'));
  selected('Layer 2');
});

it('REQ-010 and REQ-009 rename a layer only when the dialog is confirmed and keep shortcuts out of it', async () => {
  await workspace();
  const canceled = openLayer('Layer 1');
  expect(canceled.name.value).toBe('Layer 1');
  canceled.type('Sky');
  fireEvent.keyDown(canceled.name, { key: 'l' });
  canceled.press('Cancel');
  expect([layerOrder(), button('Undo').matches(':disabled')]).toEqual([['Layer 1'], true]);
  expect(button('Pencil').getAttribute('aria-pressed')).toBe('true');
  const { type, press, issue, name } = openLayer('Layer 1');
  type('  ');
  press('Save changes');
  await vi.waitFor(() => expect(issue()).toMatch(/non-whitespace/));
  expect(name.value).toBe('  ');
  type('空');
  press('Save changes');
  await dialogClosed();
  expect(button('空').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Undo'));
  expect(layerOrder()).toEqual(['Layer 1']);
});

it('REQ-010 edits the layer of the row, not the selected one, and leaves the selection as it is', async () => {
  await workspace();
  for (let count = 0; count < 2; count++) fireEvent.click(button('Add layer'));
  const isSelected = () => expect(button('Layer 3').getAttribute('aria-pressed')).toBe('true');
  const { type, press } = openLayer('Layer 1');
  isSelected();
  type('Ground');
  press('Save changes');
  await dialogClosed();
  isSelected();
  expect(layerOrder()).toEqual(['Layer 3', 'Layer 2', 'Ground']);
  await deleteLayer('Layer 2');
  isSelected();
  expect(layerOrder()).toEqual(['Layer 3', 'Ground']);
  fireEvent.click(button('Undo'));
  isSelected();
  expect(layerOrder()).toEqual(['Layer 3', 'Layer 2', 'Ground']);
});

it('REQ-010 tells in the dialog why the last layer stays and keeps the name typed there', async () => {
  await workspace();
  const { type, press, issue, name } = openLayer('Layer 1');
  type('Sky');
  press('Delete layer');
  await vi.waitFor(() => expect(issue()).toMatch(/last layer/));
  expect([name.value, layerOrder(), button('Undo').matches(':disabled')]).toEqual(['Sky', ['Layer 1'], true]);
});

it('REQ-010 reports locked drawing and deletion without adding a history entry', async () => {
  const { canvas } = await workspace();
  fireEvent.click(button('Add layer'));
  fireEvent.click(button('Locked — Layer 2'));
  fireEvent.pointerDown(canvas, { pointerId: 2, clientX: 15, clientY: 25, button: 0 });
  expect(screen.getByRole('alert').textContent).toMatch(/locked/);
  const { press, issue } = openLayer('Layer 2');
  press('Delete layer');
  await vi.waitFor(() => expect(issue()).toMatch(/locked/));
  press('Cancel');
  expect(button('Layer 2').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Undo'));
  expect(button('Locked — Layer 2').getAttribute('aria-pressed')).toBe('false');
  fireEvent.click(button('Undo'));
  expect(button('Layer 1').getAttribute('aria-pressed')).toBe('true');
});

it('REQ-031 applies one RGBA decision to the canvas as one undoable edit', async () => {
  const { canvas, draw } = await workspace();
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 15, clientY: 25 });
  expect(currentColor()).toBe('1#181818FF');
  await saveColor('Edit color', { RGB: '#abcdef', Alpha: '128' });
  const pixels = new Uint8ClampedArray(4096);
  pixels.set([171, 205, 239, 128]);
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: pixels }), 0, 0);
  fireEvent.click(button('Undo'));
  pixels.set([24, 24, 24, 255]);
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: pixels }), 0, 0);
  expect(currentColor()).toBe('1#181818FF');
  expect(button('Undo')).toHaveProperty('disabled', false);
  fireEvent.click(button('Redo'));
  expect(currentColor()).toBe('1#ABCDEF80');
  fireEvent.click(button('Color 0'));
  expect(button('Edit color…')).toHaveProperty('disabled', true);
  expect(currentColor()).toBe('0Transparent · fixed');
});

it('REQ-031 selects an appended color and keeps a usable color when undo removes it', async () => {
  const { canvas, draw } = await workspace();
  fireEvent.click(button('Color 0'));
  await saveColor('Add color', { RGB: '#010203', Alpha: '254' });
  expect(button('Color 16').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Undo'));
  expect(screen.queryByRole('button', { name: 'Color 16' })).toBeNull();
  expect(button('Color 15').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Redo'));
  fireEvent.click(button('Color 16'));
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray([1, 2, 3, 254]) }), 0, 0);
});

it('REQ-031 deletes an unused color and keeps the selected color through Undo and Redo', async () => {
  await workspace();
  fireEvent.click(button('Color 4'));
  const fourth = currentColor();
  fireEvent.click(button('Color 3'));
  const third = currentColor();
  openColor('Edit color').delete();
  await dialogClosed();
  expect(currentColor()).toBe(fourth?.replace('4', '3'));
  expect(screen.queryByRole('button', { name: 'Color 15' })).toBeNull();
  fireEvent.click(button('Undo'));
  expect(currentColor()).toBe(fourth);
  fireEvent.click(button('Redo'));
  expect(currentColor()).toBe(fourth?.replace('4', '3'));
  fireEvent.click(button('Undo'));
  fireEvent.click(button('Color 3'));
  expect(currentColor()).toBe(third);
  fireEvent.click(button('Redo'));
  expect(currentColor()).toBe(fourth?.replace('4', '3'));
});

it('REQ-031 selects the last color left after the last one is deleted', async () => {
  await workspace();
  fireEvent.click(button('Color 15'));
  openColor('Edit color').delete();
  await dialogClosed();
  expect(currentColor()).toMatch(/^14#/);
  expect(screen.queryByRole('button', { name: 'Color 15' })).toBeNull();
});

it.each([
  ['the keyboard', 0],
  ['the mouse', 1],
])('REQ-031 moves the focus to the transparent color only after %s deletes the last other one', async (_, detail) => {
  const project = JSON.parse(PROJECT_WITH_UUIDS);
  project.images[0].palette = ['#00000000', '#FF0000FF', '#00FF00FF'];
  for (const layer of project.images[0].frames[0].cels) layer.pixels = '0'.repeat(layer.pixels.length);
  await workspace();
  manage();
  await openProject(JSON.stringify(project));
  await openImage();
  for (const isLast of [false, true]) {
    fireEvent.click(button('Edit color…'));
    fireEvent.click(screen.getByRole('button', { name: 'Delete color' }), { detail });
    await dialogClosed();
    expect(document.activeElement === button('Color 0')).toBe(isLast && detail === 0);
  }
});

it('REQ-031 tells in the dialog where a color is used instead of deleting it, and keeps the input', async () => {
  const { canvas } = await workspace();
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 15, clientY: 25 });
  fireEvent.click(button('Visible — Layer 1'));
  const dialog = openColor('Edit color', { RGB: '#010203' });
  dialog.delete();
  await vi.waitFor(() => expect(dialog.issue()).toMatch(/color 1 is used on "Layer 1", first in frame 1 of 1/));
  expect(dialog.values()).toEqual(['#010203', '255']);
  dialog.cancel();
  expect(currentColor()).toBe('1#181818FF');
  expect(button('Color 15')).toBeDefined();
  expect(screen.queryByRole('button', { name: 'Delete color' })).toBeNull();
});

it('REQ-004 and REQ-031 offer no Paste of a color that was deleted after it was cut', async () => {
  const { canvas } = await workspace();
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 15, clientY: 25 });
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.keyDown(document, { key: 'x', ctrlKey: true });
  const canPaste = () => !button('Paste').matches(':disabled');
  expect(canPaste()).toBe(true);
  fireEvent.click(button('Color 2'));
  openColor('Edit color').delete();
  await dialogClosed();
  expect(canPaste()).toBe(true);
  fireEvent.click(button('Color 1'));
  openColor('Edit color').delete();
  await dialogClosed();
  expect(canPaste()).toBe(false);
});

it('REQ-010 and REQ-031 disable layer and palette controls until the stroke ends', async () => {
  const { canvas } = await workspace();
  fireEvent.pointerDown(canvas, { pointerId: 2, clientX: 15, clientY: 25, button: 0 });
  const controls = [
    button('Color 2'),
    button('Add color…'),
    button('Edit color…'),
    button('Add layer'),
    button('Locked — Layer 1'),
    button('Edit — Layer 1…'),
  ];
  expect(controls.every((control) => control.matches(':disabled'))).toBe(true);
  fireEvent.pointerCancel(canvas, { pointerId: 2 });
  expect(controls.some((control) => control.matches(':disabled'))).toBe(false);
  fireEvent.pointerDown(canvas, { pointerId: 3, clientX: 15, clientY: 25, button: 0 });
  fireEvent.pointerUp(canvas, { pointerId: 3, clientX: 15, clientY: 25 });
  expect(controls.some((control) => control.matches(':disabled'))).toBe(false);
});

it('REQ-010 explains the layer limit and keeps the selected layer and undo history', async () => {
  await workspace();
  const add = button('Add layer');
  for (let i = 1; i <= 16; i++) fireEvent.click(add);
  expect(screen.getByRole('alert').textContent).toMatch(/layer.*resource limit/i);
  expect(button('Layer 16').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Undo'));
  expect(button('Layer 15').getAttribute('aria-pressed')).toBe('true');
});

it.each([
  ['Add color', '256'],
  ['Add color', ''],
  ['Edit color', '1.5'],
] as const)('REQ-031 refuses in the dialog to %s with the alpha "%s" and keeps the input', async (title, alpha) => {
  await workspace();
  fireEvent.click(button('Color 3'));
  const dialog = openColor(title, { RGB: '#010203', Alpha: alpha });
  dialog.save();
  await vi.waitFor(() => expect(dialog.issue()).toMatch(/alpha.*integer in range/i));
  expect(dialog.values()).toEqual(['#010203', alpha]);
  dialog.cancel();
  expect(button('Undo')).toHaveProperty('disabled', true);
  expect(button('Color 3').getAttribute('aria-pressed')).toBe('true');
  expect(screen.queryByRole('button', { name: 'Color 16' })).toBeNull();
});

it('REQ-031 starts from the current color and changes nothing when canceled', async () => {
  await workspace();
  fireEvent.click(button('Color 4'));
  const before = currentColor();
  for (const title of ['Add color', 'Edit color'] as const) {
    const dialog = openColor(title);
    const [rgb, alpha] = dialog.values();
    expect(before).toBe(`4${rgb.toUpperCase()}${Number(alpha).toString(16).toUpperCase()}`);
    fireEvent.input(screen.getByLabelText('RGB'), { target: { value: '#010203' } });
    dialog.cancel();
    expect([screen.queryByRole('dialog'), currentColor()]).toEqual([null, before]);
  }
  expect(button('Undo')).toHaveProperty('disabled', true);
  expect(screen.queryByRole('button', { name: 'Color 16' })).toBeNull();
});

it('REQ-031 explains the limit of colors in the dialog that would pass it', async () => {
  const colors = Array.from({ length: 256 }, (_, index) => `#0000${index.toString(16).padStart(2, '0')}FF`);
  const project = JSON.parse(PROJECT_WITH_UUIDS);
  project.images[0].palette = ['#00000000', ...colors.slice(1)];
  await workspace();
  manage();
  await openProject(JSON.stringify(project));
  await openImage();
  const dialog = openColor('Add color');
  dialog.save();
  await vi.waitFor(() => expect(dialog.issue()).toMatch(/^Cannot add another color \(256 present\) — /));
});

it('REQ-010 toggles visibility and lock on an unselected row without changing selection', async () => {
  await workspace();
  fireEvent.click(button('Add layer'));
  fireEvent.click(button('Visible — Layer 1'));
  fireEvent.click(button('Locked — Layer 1'));
  expect(button('Visible — Layer 1').getAttribute('aria-pressed')).toBe('false');
  expect(button('Locked — Layer 1').getAttribute('aria-pressed')).toBe('true');
  expect(button('Visible — Layer 2').getAttribute('aria-pressed')).toBe('true');
  expect(button('Locked — Layer 2').getAttribute('aria-pressed')).toBe('false');
  expect(button('Layer 2').getAttribute('aria-pressed')).toBe('true');
  expect(screen.queryByRole('button', { name: /^(Visible|Locked)$/ })).toBeNull();
});

it('REQ-010 and REQ-031 scroll only the affected list to reveal a selection beyond either edge', async () => {
  const { canvas } = await workspace();
  const palette = button('Color 1').parentElement;
  const layers = button('Layer 1').parentElement?.parentElement;
  if (!palette || !layers) throw new Error('Missing list');
  const frame = screen.getByLabelText('Viewport');
  const rect = new DOMRect(0, 100, 150, 100);
  vi.spyOn(palette, 'getBoundingClientRect').mockReturnValue(rect);
  vi.spyOn(layers, 'getBoundingClientRect').mockReturnValue(rect);
  const measure = HTMLElement.prototype.getBoundingClientRect;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (this.getAttribute('aria-label') === 'Color 16') return new DOMRect(0, 230, 30, 30);
    if (this.parentElement === layers && this.textContent === 'Layer 1') return new DOMRect(0, 60, 130, 30);
    return measure.call(this);
  });
  await saveColor('Add color');
  expect(palette.scrollTop).toBe(60);
  fireEvent.click(button('Add layer'));
  layers.scrollTop = 90;
  fireEvent.click(button('Layer 1'));
  expect(layers.scrollTop).toBe(50);
  expect(palette.scrollTop).toBe(60);
  expect([document.documentElement, frame, canvas].map((node) => node.scrollTop)).toEqual([0, 0, 0]);
});

it('REQ-007 picks a visible pixel on a locked layer without adding history', async () => {
  const { canvas } = await workspace();
  fireEvent.click(button('Color 2'));
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 15, clientY: 25 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 15, clientY: 25 });
  fireEvent.click(button('Locked — Layer 1'));
  fireEvent.click(button('Color 1'));
  fireEvent.keyDown(document, { key: 'o' });
  fireEvent.pointerDown(canvas, { pointerId: 2, button: 0, clientX: 15, clientY: 25 });
  expect(button('Color 2').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Undo'));
  expect(button('Locked — Layer 1').getAttribute('aria-pressed')).toBe('false');
});

it('REQ-004 and REQ-009 show a clipped reverse selection at the current zoom without history', async () => {
  const { canvas } = await workspace();
  fireEvent.keyDown(document, { key: 'r' });
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 35, clientY: 35 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: -5, clientY: 0 });
  const box = screen.getByLabelText('Selection');
  expect([box.style.width, box.style.height]).toEqual(['48px', '32px']);
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 315, clientY: 325 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 415, clientY: 425 });
  expect([box.style.width, box.style.height]).toEqual(['32px', '32px']);
  fireEvent.keyDown(document, { key: '1' });
  expect(box.style.width).toBe('2px');
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  expect(box.style.height).toBe('32px');
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(screen.queryByLabelText('Selection')).toBeNull();
  expect(button('Undo')).toHaveProperty('disabled', true);
});

it('REQ-003, REQ-004 and REQ-005 name each tool of the image with its shortcut, in one order', async () => {
  await workspace();
  const tools = [
    'Undo (Ctrl+Z)',
    'Redo (Ctrl+Y)',
    'Pencil (N)',
    'Fill (Shift+B)',
    'Eraser (Shift+E)',
    'Line (L)',
    'Rectangle (U)',
    'Color picker (O)',
    'Select (R)',
  ];
  expect(toolbarTitles()).toEqual(tools);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  expect(toolbarTitles()).toEqual([
    ...tools,
    'Cut (Ctrl+X)',
    'Copy (Ctrl+C)',
    'Paste (Ctrl+V)',
    'Delete (Delete)',
    'Flip horizontal',
    'Flip vertical',
    'Rotate',
  ]);
});

it('REQ-004 shows the selection tools only while something is selected or copied', async () => {
  await workspace();
  expect(selectionTools()).toEqual([]);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  const selected = ['Cut', 'Copy', 'Paste off', 'Delete', 'Flip horizontal', 'Flip vertical', 'Rotate'];
  expect(selectionTools()).toEqual(selected);
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(selectionTools()).toEqual([]);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Copy'));
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(selectionTools()).toEqual([
    'Cut off',
    'Copy off',
    'Paste',
    'Delete off',
    'Flip horizontal off',
    'Flip vertical off',
    'Rotate off',
  ]);
  fireEvent.click(button('Paste'));
  expect(selectionTools()).toEqual([
    'Cut off',
    'Copy off',
    'Paste',
    'Delete off',
    'Flip horizontal',
    'Flip vertical',
    'Rotate',
  ]);
});

it('REQ-004 cuts one pixel, pastes it at the selection, nudges it and commits once', async () => {
  const { canvas, draw } = await workspace();
  const point = { pointerId: 1, button: 0, clientX: 15, clientY: 25 };
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerUp(canvas, point);
  fireEvent.click(button('Select'));
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerUp(canvas, point);
  expect(button('Paste')).toHaveProperty('disabled', true);
  fireEvent.keyDown(document, { key: 'x', metaKey: true });
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 0, 0);
  fireEvent.keyDown(document, { key: 'v', ctrlKey: true });
  fireEvent.keyDown(document, { key: 'ArrowRight' });
  fireEvent.keyDown(document, { key: 'Enter' });
  expect(screen.queryByLabelText('Selection')).toBeNull();
  fireEvent.click(button('Undo'));
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 1, 0);
  fireEvent.click(button('Undo'));
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ data: new Uint8ClampedArray([24, 24, 24, 255]) }),
    0,
    0,
  );
});

it('REQ-004 moves the original rectangle beyond the canvas, transforms it and restores it on Escape or Undo', async () => {
  const { canvas, draw } = await workspace();
  const point = { pointerId: 1, button: 0, clientX: 15, clientY: 25 };
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerUp(canvas, point);
  fireEvent.click(button('Select'));
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerUp(canvas, { ...point, clientX: 25 });
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerMove(canvas, { ...point, clientX: 5 });
  fireEvent.pointerUp(canvas, { ...point, clientX: 5 });
  expect(screen.getByLabelText('Selection').style.left).toBe('-16px');
  fireEvent.click(button('Flip horizontal'));
  fireEvent.click(button('Rotate'));
  fireEvent.click(button('Flip vertical'));
  expect(screen.getByLabelText('Selection').style.height).toBe('32px');
  fireEvent.click(button('Undo'));
  expect(screen.queryByLabelText('Selection')).toBeNull();
  expect(button('Undo')).toHaveProperty('disabled', false);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Copy'));
  fireEvent.click(button('Paste'));
  fireEvent.keyDown(document, { key: 'ArrowRight' });
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 1, 0);
  expect(screen.queryByLabelText('Selection')).toBeNull();
});

it.each([
  'Layer 2',
  'Pencil',
  'Color 2',
  'Visible — Layer 2',
  'Edit color…',
  'Add color…',
  'Add layer',
  'Edit — Layer 2…',
  'Paste',
])('REQ-004 commits a floating edit before %s', async (next) => {
  const { canvas } = await workspace();
  dot(canvas, 0);
  fireEvent.click(button('Add layer'));
  fireEvent.click(button('Layer 1'));
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Copy'));
  fireEvent.click(button('Flip horizontal'));
  const commit = vi.spyOn(core.WasmEditor.prototype, 'commit');
  fireEvent.click(button(next));
  expect(commit).toHaveBeenCalledOnce();
  expect(screen.queryByRole('alert')).toBeNull();
  expect(screen.queryByLabelText('Selection') !== null).toBe(next === 'Paste');
});

it.each(['Undo', 'Escape'])('REQ-004 and REQ-005 hold redo back until %s cancels a floating edit', async (cancel) => {
  const { canvas, draw } = await workspace();
  dot(canvas, 0);
  dot(canvas, 1);
  fireEvent.click(button('Undo'));
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Flip horizontal'));
  const commit = vi.spyOn(core.WasmEditor.prototype, 'commit');
  fireEvent.keyDown(document, { key: 'y', ctrlKey: true });
  fireEvent.keyDown(document, { key: 'Z', ctrlKey: true, shiftKey: true });
  expect(commit).not.toHaveBeenCalled();
  expect(screen.queryByRole('alert')).toBeNull();
  expect(screen.getByLabelText('Selection')).toBeDefined();
  expect(button('Redo')).toHaveProperty('disabled', true);
  if (cancel === 'Undo') fireEvent.click(button('Undo'));
  else fireEvent.keyDown(document, { key: 'Escape' });
  fireEvent.click(button('Redo'));
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ data: new Uint8ClampedArray([24, 24, 24, 255]) }),
    1,
    0,
  );
});

it.each(['Undo', 'Escape'])('REQ-004 and REQ-009 cancel floating pixels on %s during a pan', async (cancel) => {
  const { canvas } = await workspace();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Flip horizontal'));
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 1, clientX: 15, clientY: 25 });
  if (cancel === 'Undo') pressKey('z', { ctrlKey: true });
  else pressKey('Escape');
  expect(screen.queryByLabelText('Selection')).toBeNull();
  expect(button('Undo')).toHaveProperty('disabled', true);
});

it('REQ-004 applies a floating selection on a press in the margin around the image', async () => {
  const { frame } = await viewport();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Rotate'));
  fireEvent.pointerDown(frame, { pointerId: 1, button: 0, clientX: 45, clientY: 65 });
  expect(screen.queryByLabelText('Selection')).toBeNull();
});

it('REQ-004 keeps the selection across layers and clears it on Undo or another tool', async () => {
  await workspace();
  fireEvent.click(button('Add layer'));
  for (const [name, isKept] of [
    ['Layer 1', true],
    ['Undo', false],
    ['Line', false],
  ] as const) {
    fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
    fireEvent.click(button(name));
    expect(screen.queryByLabelText('Selection') !== null).toBe(isKept);
  }
});

it('REQ-004 keeps native editing, page copy and IME shortcuts out of region actions', async () => {
  const { canvas } = await workspace();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  chooseMenuItem('Connect…');
  const name = screen.getByLabelText('Connection code');
  name.focus();
  for (const key of ['a', 'c', 'v', 'x', 'Delete'])
    expect(fireEvent.keyDown(name, { key, ctrlKey: key !== 'Delete' })).toBe(true);
  fireEvent.click(button('Cancel'));
  const selection = document.getSelection();
  selection?.selectAllChildren(screen.getByText('Frames'));
  expect(fireEvent.keyDown(document, { key: 'c', ctrlKey: true })).toBe(true);
  selection?.removeAllRanges();
  fireEvent.compositionStart(document);
  expect(fireEvent.keyDown(document, { key: 'c', ctrlKey: true })).toBe(true);
  fireEvent.compositionEnd(document);
  expect(button('Paste')).toHaveProperty('disabled', true);
  fireEvent.keyDown(document, { key: 'c', ctrlKey: true });
  fireEvent.keyDown(document, { key: 'v', metaKey: true });
  fireEvent.keyDown(document, { key: 'ArrowLeft' });
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 325, clientY: 25 });
  expect(screen.queryByLabelText('Selection')).toBeNull();
  expect(button('Undo')).toHaveProperty('disabled', true);
});

it('REQ-004 leaves a click inside a selection available for copy until the pointer actually moves', async () => {
  const { canvas } = await workspace();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  const point = { pointerId: 1, button: 0, clientX: 15, clientY: 25 };
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerUp(canvas, point);
  expect(button('Copy')).toHaveProperty('disabled', false);
  fireEvent.click(button('Locked — Layer 1'));
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerMove(canvas, { ...point, clientX: 25 });
  fireEvent.pointerUp(canvas, { ...point, clientX: 25 });
  expect(screen.getByRole('alert').textContent).toMatch(/locked/);
  expect(screen.getByLabelText('Selection').style.left).toBe('0px');
  fireEvent.click(button('Copy'));
  expect(button('Paste')).toHaveProperty('disabled', false);
});

it('REQ-004 leaves Enter to the focused button while a selection floats, and ignores its repeats after the focus is lost', async () => {
  await workspace();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Rotate'));
  const rotate = button('Rotate');
  rotate.focus();
  expect(fireEvent.keyDown(rotate, { key: 'Enter' })).toBe(true);
  expect(screen.getByLabelText('Selection')).toBeDefined();
  rotate.blur();
  expect(fireEvent.keyDown(document, { key: 'Enter', repeat: true })).toBe(false);
  expect(screen.getByLabelText('Selection')).toBeDefined();
  expect(fireEvent.keyDown(document, { key: 'Enter' })).toBe(false);
  expect(screen.queryByLabelText('Selection')).toBeNull();
});

it('REQ-033 leaves Enter to the focused link of the project while a selection floats', async () => {
  await workspace();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Rotate'));
  const link = projectLink();
  link.focus();
  expect(fireEvent.keyDown(link, { key: 'Enter' })).toBe(true);
  expect(screen.getByLabelText('Selection')).toBeDefined();
});

it('REQ-004 and REQ-009 center an invisible paste in the visible image and preserve visible placement', async () => {
  const { canvas } = await viewport();
  const start = { pointerId: 1, button: 0, clientX: 125, clientY: 105 };
  fireEvent.click(button('Select'));
  fireEvent.pointerDown(canvas, start);
  fireEvent.pointerUp(canvas, { ...start, clientX: 141, clientY: 121 });
  fireEvent.click(button('Copy'));
  fireEvent.click(button('Paste'));
  expect(selectionPosition()).toEqual(['16px', '0px']);
  fireEvent.keyDown(document, { key: 'ArrowUp' });
  fireEvent.keyDown(document, { key: 'ArrowUp' });
  fireEvent.click(button('Paste'));
  expect(selectionPosition()).toEqual(['240px', '240px']);
  fireEvent.keyDown(document, { key: 'Escape' });
  fireEvent.keyDown(document, { key: '+' });
  fireEvent.click(button('Paste'));
  expect(selectionPosition()).toEqual(['360px', '360px']);
});

function downloads() {
  const create = vi.fn((_blob: Blob) => 'blob:output');
  const revoke = vi.fn();
  vi.stubGlobal(
    'URL',
    class extends URL {
      static createObjectURL = create;
      static revokeObjectURL = revoke;
    },
  );
  const names: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    names.push(this.download);
  });
  return { names, create, revoke };
}

it('REQ-025 and REQ-006 download the committed project and its native PNG and release URLs', async () => {
  const { names, create, revoke } = downloads();
  await workspace();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Rotate'));
  const commit = vi.spyOn(core.WasmEditor.prototype, 'commit');
  chooseMenuItem('Export PNG');
  expect(commit).toHaveBeenCalledTimes(1);
  manage();
  chooseMenuItem('Download');
  expect(names).toEqual(['Untitled.png', 'Untitled.chiyogami.json']);
  expect(create.mock.calls.map(([blob]) => blob.type)).toEqual(['image/png', 'application/json']);
  await vi.waitFor(() => expect(revoke).toHaveBeenCalledTimes(2));
});

function dialogs() {
  Object.assign(HTMLDialogElement.prototype, {
    showModal(this: HTMLDialogElement) {
      this.open = true;
    },
    close(this: HTMLDialogElement) {
      this.open = false;
    },
  });
  HTMLElement.prototype.hidePopover = function () {
    togglePopover(this, false);
  };
}
function pressPopoverButton({ target }: Event) {
  const id = target instanceof Element && target.closest('[popovertarget]')?.getAttribute('popovertarget');
  const popover = id && document.getElementById(id);
  if (popover) togglePopover(popover, !popover.style.display);
}
function togglePopover(popover: HTMLElement, isShown: boolean) {
  const announce = (type: string) =>
    fireEvent(popover, Object.assign(new Event(type), { newState: isShown ? 'open' : 'closed' }));
  announce('beforetoggle');
  if (!isShown && popover.contains(document.activeElement))
    document.querySelector<HTMLElement>(`[popovertarget="${popover.id}"]`)?.focus();
  popover.style.display = isShown ? 'flex' : '';
  announce('toggle');
}
function chooseJson(json: string) {
  fireEvent.change(screen.getByLabelText('Project JSON'), { target: { files: [new File([json], 'chosen.json')] } });
}

async function openProject(json: string) {
  chooseMenuItem('Open…');
  fireEvent.change(screen.getByLabelText('Project JSON'), { target: { files: [new File([json], 'opened.json')] } });
  await screen.findByRole('button', { name: 'Replace' });
  await confirm('Replace');
}

function dialogButtons() {
  return within(screen.getByRole('dialog'))
    .getAllByRole('button')
    .map(({ textContent, classList }) => textContent + (classList.contains('danger') ? ' (danger)' : ''));
}

async function startProject() {
  chooseMenuItem('New…');
  await screen.findByLabelText('Name');
}

async function confirm(action: string) {
  fireEvent.click(button(action));
  await vi.waitFor(() => expect(screen.queryByRole('button', { name: action })).toBeNull(), LARGE_PROJECT);
}

function importPng(name: string) {
  chooseMenuItem('Import PNG…');
  fireEvent.change(screen.getByLabelText('Project PNG'), {
    target: { files: [new File([indexedPng(2, [0])], name)] },
  });
}

function fillField(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}
it('REQ-001 and REQ-009 create a project by name and add a rectangular image with the supplied palette', async () => {
  const { draw } = await workspace();
  manage();
  await startProject();
  fillField('Name', '背景');
  fireEvent.click(button('Create'));
  expect(shownProject()).toBe('Untitled');
  await confirm('Replace');
  expect(shownProject()).toBe('背景');
  expect(document.title).toBe('背景 – chiyogami');
  chooseMenuItem('Add Image…');
  const dialog = within(screen.getByRole('dialog', { name: 'Add image' }));
  fireEvent.change(dialog.getByLabelText('Width'), { target: { value: '3' } });
  fireEvent.change(dialog.getByLabelText('Height'), { target: { value: '1' } });
  fireEvent.change(dialog.getByLabelText('Palette (RRGGBBAA)'), { target: { value: '00000000 ff0080ff' } });
  fireEvent.click(dialog.getByRole('button', { name: 'Add image' }));
  const image = await screen.findByLabelText('Canvas');
  expect(image).toHaveProperty('width', 3);
  expect(image).toHaveProperty('height', 1);
  expect(document.title).toContain('背景');
  expect(screen.queryByRole('button', { name: 'Color 2' })).toBeNull();
  vi.spyOn(image, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 48, 16));
  Object.assign(image, { setPointerCapture: vi.fn() });
  fireEvent.pointerDown(image, { pointerId: 1, button: 0, clientX: 47, clientY: 15 });
  expect(draw).toHaveBeenLastCalledWith(
    expect.objectContaining({ data: new Uint8ClampedArray([255, 0, 128, 255]) }),
    2,
    0,
  );
  fireEvent.pointerUp(image, { pointerId: 1, clientX: 47, clientY: 15 });
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  expect(screen.getByLabelText('Selection').style.height).toBe('16px');
});

it('REQ-006 and REQ-027 refuse oversized files before reading, retry invalid JSON and open a validated replacement', async () => {
  const { everything } = agent();
  const { canvas } = await workspace();
  dot(canvas, 0);
  manage();
  const before = [cards(), everything()];
  const open = button('Project');
  const input = screen.getByLabelText('Project JSON');
  const huge = new File([], 'big.json');
  Object.defineProperty(huge, 'size', { value: 16 * 1024 * 1024 + 1 });
  const read = vi.spyOn(huge, 'arrayBuffer');
  const choose = (file: File) => {
    chooseMenuItem('Open…');
    fireEvent.change(input, { target: { files: [file] } });
  };
  choose(huge);
  expect(read).not.toHaveBeenCalled();
  expect(screen.getByRole('alert').textContent).toMatch(/resource limit/);
  const bad = new File(['{'], 'bad.json');
  const reads = vi.spyOn(bad, 'arrayBuffer');
  for (let i = 0; i < 2; i++) {
    choose(bad);
    expect((await screen.findByRole('alert')).textContent).toMatch(/invalid/);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(shownProject()).toBe('Untitled');
    expect([cards(), everything()]).toEqual(before);
  }
  expect(reads).toHaveBeenCalledTimes(2);
  const source = projectWithImage('Imported', 1, 1, new Uint8Array(4));
  const file = new File([new Uint8Array(source.json())], 'import.json');
  source.free();
  choose(file);
  await screen.findByRole('button', { name: 'Replace' });
  await confirm('Replace');
  expect(shownProject()).toBe('Imported');
  expect(document.activeElement).toBe(open);
  await openImage();
  expect(button('Color 0').getAttribute('aria-pressed')).toBe('true');
  expect(screen.getByLabelText('Canvas')).toHaveProperty('width', 1);
});

it.each([
  ['森/空:*?', '森_空___'],
  ['CON', '_CON'],
  ['', 'Untitled'],
  ['a. ', 'a'],
  ['x'.repeat(61), 'x'.repeat(60)],
])('REQ-006 and REQ-025 download a project named "%s" as "%s"', async (name, stem) => {
  const { names } = downloads();
  await workspace();
  manage();
  await startProject();
  fillField('Name', name);
  fireEvent.click(button('Create'));
  await confirm('Replace');
  chooseMenuItem('Add Image…');
  fireEvent.click(within(screen.getByRole('dialog', { name: 'Add image' })).getByRole('button', { name: 'Add image' }));
  await screen.findByLabelText('Canvas');
  chooseMenuItem('Export PNG');
  manage();
  chooseMenuItem('Download');
  await openImage();
  fireEvent.click(button('Add frame'));
  chooseMenuItem('Export sheet…');
  fireEvent.click(button('Export ZIP'));
  await vi.waitFor(() => expect(names).toEqual([`${stem}.png`, `${stem}.chiyogami.json`, `${stem}.zip`]));
});

it('REQ-005 and REQ-006 release only the candidate on cancel and the old editor on replace under StrictMode', async () => {
  await seedDefaultProject();
  canvasApi();
  const { names } = downloads();
  const freed: string[] = [];
  const free = core.WasmEditor.prototype.free;
  vi.spyOn(core.WasmEditor.prototype, 'free').mockImplementation(function (this: core.WasmEditor) {
    freed.push(this.name());
    free.call(this);
  });
  const { everything } = agent();
  const app = render(
    <StrictMode>
      <Page />
    </StrictMode>,
  );
  const canvas = await openImage();
  acceptPointers(canvas);
  dot(canvas, 0);
  fireEvent.click(button('Add layer'));
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Copy'));
  fireEvent.keyDown(document, { key: '1' });
  expect(screen.getByLabelText('Zoom').textContent).toBe('1×');
  manage();
  const before = [cards(), everything()];
  const create = async (name: string) => {
    await startProject();
    fillField('Name', name);
    fireEvent.click(button('Create'));
  };
  await create('Discard');
  fireEvent.keyDown(document, { key: 'z', ctrlKey: true });
  fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Download' }));
  expect(names).toEqual(['Untitled.chiyogami.json']);
  expect(freed).toEqual([]);
  fireEvent(screen.getByRole('dialog'), new Event('cancel', { cancelable: true }));
  expect(freed).toEqual(['Discard']);
  expect([cards(), everything()]).toEqual(before);
  await openImage();
  expect(button('Layer 2')).toBeDefined();
  manage();
  await create('Current');
  await confirm('Replace');
  expect(freed).toEqual(['Discard', 'Untitled']);
  expect(shownProject()).toBe('Current');
  await create('Pending');
  app.unmount();
  expect(freed.toSorted()).toEqual(['Current', 'Discard', 'Pending', 'Untitled']);
});

it('REQ-006 and REQ-033 starts afresh when the project just edited is opened again', async () => {
  const { create } = downloads();
  const { call } = agent();
  const { canvas } = await workspace();
  dot(canvas, 0);
  fireEvent.click(button('Add layer'));
  fireEvent.click(button('Color 2'));
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Copy'));
  fireEvent.keyDown(document, { key: '1' });
  manage();
  const [[, address]] = cards();
  chooseMenuItem('Download');
  await openProject((await create.mock.lastCall?.[0].text()) ?? '');
  await openImage();
  expect([location.pathname, revisionOf(call('get_project'))]).toEqual([address, expect.stringMatching(/-0$/)]);
  expect(['Undo', 'Redo'].map((name) => button(name).matches(':disabled'))).toEqual([true, true]);
  expect(selectionTools()).toEqual([]);
  expect(['Layer 1', 'Color 1', 'Pencil'].map((name) => button(name).getAttribute('aria-pressed'))).toEqual([
    'true',
    'true',
    'true',
  ]);
  expect([screen.queryByLabelText('Selection'), screen.getByLabelText('Zoom').textContent]).toEqual([null, '16×']);
});

it('REQ-006 ignores a file read or refused after cancellation or unmount', async () => {
  await seedDefaultProject();
  canvasApi();
  const app = render(<Page />);
  await screen.findByRole('button', { name: 'Project' });
  const read = vi.spyOn(core.WasmEditor, 'openJson');
  for (const ending of ['read', 'refused', 'unmount']) {
    const deferred = Promise.withResolvers<ArrayBuffer>();
    const file = new File([], 'late.json');
    vi.spyOn(file, 'arrayBuffer').mockReturnValue(deferred.promise);
    chooseMenuItem('Open…');
    await act(async () => {});
    fireEvent.change(screen.getByLabelText('Project JSON'), { target: { files: [file] } });
    if (ending === 'unmount') app.unmount();
    else {
      fireEvent.click(button('Cancel'));
      await startProject();
    }
    if (ending === 'refused') deferred.reject(new Error('The file is gone'));
    else deferred.resolve(new ArrayBuffer(0));
    await Promise.allSettled([deferred.promise]);
    await Promise.resolve();
    expect(read).not.toHaveBeenCalled();
    if (ending === 'unmount') continue;
    expect(screen.queryByRole('alert')).toBeNull();
    fireEvent.click(button('Cancel'));
  }
});

function starFile() {
  return new File([PROJECT_WITH_UUIDS], 'star.chiyogami.json');
}

interface Dragged {
  target: Element;
  files: File[];
  types: string[];
  isFolder: boolean;
}
function dragFiles(
  type: 'dragenter' | 'dragover' | 'dragleave' | 'drop',
  { target = document.body, files = [], types = ['Files'], isFolder = false }: Partial<Dragged> = {},
) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const items = files.map(() => ({ webkitGetAsEntry: () => ({ isDirectory: isFolder }) }));
  const dataTransfer = { types, files, items, dropEffect: 'uninitialized' };
  Object.defineProperty(event, 'dataTransfer', { value: dataTransfer });
  fireEvent(target, event);
  return { isCancelled: event.defaultPrevented, dropEffect: dataTransfer.dropEffect };
}

async function emptyPage() {
  canvasApi();
  render(<Page />);
  await screen.findByRole('button', { name: 'New…' });
}

async function projectPage() {
  await seedDefaultProject();
  canvasApi();
  render(<Page />);
  await screen.findByText('1 image');
}

describe('dropping a project file', () => {
  const OVERLAY = 'Drop a project file to open it';

  function expectRefusedDrop() {
    const file = starFile();
    const read = vi.spyOn(file, 'arrayBuffer');
    dragFiles('dragenter', { files: [file] });
    expect(screen.queryByText(OVERLAY)).toBeNull();
    expect(dragFiles('dragover', { files: [file] })).toEqual({ isCancelled: true, dropEffect: 'none' });
    expect(screen.queryByText(OVERLAY)).toBeNull();
    expect(dragFiles('drop', { files: [file] }).isCancelled).toBe(true);
    expect(read).not.toHaveBeenCalled();
  }

  it('REQ-006 and REQ-033 opens the file on the empty management page without confirmation', async () => {
    await emptyPage();
    expect(dragFiles('dragover', { files: [starFile()] })).toEqual({ isCancelled: true, dropEffect: 'copy' });
    expect(dragFiles('drop', { files: [starFile()] }).isCancelled).toBe(true);
    await screen.findByText('1 image');
    expect(shownProject()).toBe('Star');
    expect(screen.queryByRole('button', { name: 'Replace' })).toBeNull();
  });

  it('REQ-006 and REQ-033 asks before it replaces the open project, which Cancel keeps', async () => {
    await projectPage();
    dragFiles('drop', { files: [starFile()] });
    await screen.findByRole('button', { name: 'Replace' });
    await confirm('Cancel');
    expect(shownProject()).toBe('Untitled');
    expect(document.activeElement).toBe(button('Project'));
    dragFiles('drop', { files: [starFile()] });
    await screen.findByRole('button', { name: 'Replace' });
    await confirm('Replace');
    expect(shownProject()).toBe('Star');
  });

  it.each([
    ['several files', { files: [starFile(), starFile()] }, 'Drop one project file at a time.'],
    ['a folder', { files: [starFile()], isFolder: true }, 'Drop a project file, not a folder.'],
  ])('REQ-006 and REQ-027 reads nothing of %s and tells why', async (_what, dragged, reason) => {
    const reads = dragged.files.map((file) => vi.spyOn(file, 'arrayBuffer'));
    await projectPage();
    dragFiles('drop', dragged);
    expect(screen.getByRole('alert').textContent).toBe(reason);
    for (const read of reads) expect(read).not.toHaveBeenCalled();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(shownProject()).toBe('Untitled');
  });

  it('REQ-006 does nothing when the drop has no file', async () => {
    await projectPage();
    expect(dragFiles('drop').isCancelled).toBe(true);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('REQ-006 and REQ-027 refuses an oversized file before reading and an invalid one with the reasons of Open…, and focuses the Project button of the empty page', async () => {
    await emptyPage();
    const huge = new File([], 'big.json');
    Object.defineProperty(huge, 'size', { value: 16 * 1024 * 1024 + 1 });
    const read = vi.spyOn(huge, 'arrayBuffer');
    const files = [huge, new File([indexedPng(2, [0])], 'sprite.png'), new File(['{'], 'broken.json')];
    for (const file of files) {
      fireEvent.change(screen.getByLabelText('Project JSON'), { target: { files: [file] } });
      const reason = (await screen.findByRole('alert')).textContent;
      fireEvent.click(dismissal(reason));
      button('New…').focus();
      dragFiles('drop', { files: [file] });
      expect((await screen.findByRole('alert')).textContent).toBe(reason);
      expect(screen.queryByRole('dialog')).toBeNull();
      expect(document.activeElement).toBe(button('Project'));
      fireEvent.click(dismissal(reason));
    }
    expect(read).not.toHaveBeenCalled();
    expect(button('Asset')).toHaveProperty('disabled', true);
  });

  it('REQ-006 focuses the Project button after the reading of a dropped file is cancelled on the empty page', async () => {
    await emptyPage();
    const file = starFile();
    vi.spyOn(file, 'arrayBuffer').mockReturnValue(new Promise(() => {}));
    dragFiles('drop', { files: [file] });
    expect(document.activeElement).toBe(button('Cancel'));
    fireEvent.click(button('Cancel'));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(button('Project'));
  });

  it('REQ-006 and REQ-027 changes nothing while a dialog is open, also one that opened during the drag', async () => {
    await projectPage();
    dragFiles('dragenter', { files: [starFile()] });
    expect(screen.getByText(OVERLAY)).toBeDefined();
    await startProject();
    const file = starFile();
    const read = vi.spyOn(file, 'arrayBuffer');
    expect(dragFiles('drop', { files: [file] }).isCancelled).toBe(true);
    expect(read).not.toHaveBeenCalled();
    expectRefusedDrop();
    expect(screen.getByRole('dialog', { name: 'New project' })).toBeDefined();
    fillField('Name', 'Pending');
    fireEvent.click(button('Create'));
    expectRefusedDrop();
    expect(within(screen.getByRole('dialog', { name: 'Replace project' })).getByText('Pending')).toBeDefined();
    await confirm('Replace');
    expect(shownProject()).toBe('Pending');
  });

  it('REQ-027 and REQ-033 changes nothing while the page is loading', async () => {
    canvasApi();
    render(<Page />);
    expect(screen.getByRole('status').textContent).toBe('Loading…');
    expectRefusedDrop();
    await screen.findByRole('button', { name: 'New…' });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('REQ-027 and REQ-033 changes nothing on the page of an image, also with its list open', async () => {
    await workspace();
    const { pathname } = location;
    expectRefusedDrop();
    openDrawer();
    expectRefusedDrop();
    expect([location.pathname, document.title]).toEqual([pathname, 'Image 1 – Untitled – chiyogami']);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('REQ-027 and REQ-033 changes nothing at the address of an image not found yet', async () => {
    await seedDefaultProject();
    canvasApi();
    vi.spyOn(Autosave.prototype, 'open').mockReturnValue(new Promise<never>(() => {}));
    history.replaceState(null, '', '/images/00000000-0000-4000-8000-000000000000');
    render(<Page />);
    await screen.findByRole('button', { name: 'Project' });
    expectRefusedDrop();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.title).toBe('Untitled – chiyogami');
  });

  it('REQ-033 keeps telling where to drop while the file moves between the header and the content, until it leaves', async () => {
    await projectPage();
    const header = screen.getByRole('banner');
    const content = screen.getByText('1 image');
    dragFiles('dragenter', { target: header });
    expect(screen.getByText(OVERLAY)).toBeDefined();
    for (const [from, to] of [
      [header, content],
      [content, header],
    ]) {
      dragFiles('dragenter', { target: to });
      dragFiles('dragleave', { target: from });
      expect(screen.getByText(OVERLAY)).toBeDefined();
    }
    dragFiles('dragleave', { target: header });
    expect(screen.queryByText(OVERLAY)).toBeNull();
    dragFiles('dragenter', { target: content });
    dragFiles('drop', { target: content });
    expect(screen.queryByText(OVERLAY)).toBeNull();
  });

  it('REQ-033 leaves dragged text and links to the browser', async () => {
    await projectPage();
    for (const type of ['dragenter', 'dragover', 'drop'] as const)
      expect(dragFiles(type, { types: ['text/plain', 'text/uri-list'] })).toEqual({
        isCancelled: false,
        dropEffect: 'uninitialized',
      });
    expect(screen.queryByText(OVERLAY)).toBeNull();
  });
});

it('REQ-001 keeps invalid new projects in the form and focuses safe actions for keyboard replacement', async () => {
  await workspace();
  manage();
  await startProject();
  expect(document.activeElement).toBe(screen.getByLabelText('Name'));
  fillField('Name', '長'.repeat(101));
  fireEvent.click(button('Create'));
  expect(screen.getByRole('alert').textContent).toMatch(/name is too long/);
  expect(screen.queryByRole('button', { name: 'Replace' })).toBeNull();
  fillField('Name', '長'.repeat(100));
  fireEvent.click(button('Create'));
  expect(document.activeElement).toBe(button('Cancel'));
  fireEvent.click(button('Cancel'));
  expect(shownProject()).toBe('Untitled');
  expect(document.activeElement).toBe(button('Project'));
});

it('REQ-008 frees an editor if the page closes before its first canvas mounts', async () => {
  await seedDefaultProject();
  const free = vi.spyOn(core.WasmEditor.prototype, 'free');
  const app = render(<Page />);
  const registerTool = vi.fn((_tool: unknown, _options: { signal: AbortSignal }) => {
    app.unmount();
    return Promise.resolve();
  });
  Object.defineProperty(document, 'modelContext', { configurable: true, value: { registerTool } });
  try {
    await vi.waitFor(() => expect(registerTool).toHaveBeenCalledTimes(READING_TOOLS.length));
    expect(free).toHaveBeenCalledOnce();
    for (const [, { signal }] of registerTool.mock.calls) expect(signal.aborted).toBe(true);
  } finally {
    Reflect.deleteProperty(document, 'modelContext');
  }
});

it('REQ-008 blocks the export until a pointer stroke ends', async () => {
  const { names } = downloads();
  const { canvas } = await workspace();
  const point = { button: 0, pointerId: 7, clientX: 15, clientY: 25 };
  fireEvent.pointerDown(canvas, point);
  expect(button('Frames menu')).toHaveProperty('disabled', true);
  expect(names).toEqual([]);
  fireEvent.pointerUp(canvas, point);
  chooseMenuItem('Export PNG');
  expect(names).toEqual(['Untitled.png']);
});

it('REQ-009 fits each newly mounted project once and preserves manual zoom on resize', async () => {
  await seedDefaultProject();
  canvasApi();
  let bounds = new DOMRect(0, 0, 320, 240);
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(() => bounds);
  render(<Page />);
  const canvas = await openImage();
  expect(canvas.style.width).toBe('192px');
  fireEvent.keyDown(document, { key: '+' });
  bounds = new DOMRect(0, 0, 784, 649);
  resizeViewport();
  expect(canvas.style.width).toBe('256px');
  manage();
  chooseMenuItem('Add Image…');
  const dialog = within(screen.getByRole('dialog', { name: 'Add image' }));
  fireEvent.change(dialog.getByLabelText('Width'), { target: { value: '256' } });
  fireEvent.change(dialog.getByLabelText('Height'), { target: { value: '240' } });
  fireEvent.click(dialog.getByRole('button', { name: 'Add image' }));
  await screen.findByLabelText('Canvas');
  expect(screen.getByLabelText('Zoom').textContent).toBe('2×');
  expect(screen.getByLabelText('Canvas').style.height).toBe('480px');
});

it('REQ-011 restores the last completed edit without undo history and saves an unedited replacement', async () => {
  await seedDefaultProject();
  const { call } = agent();
  canvasApi();
  const app = render(
    <StrictMode>
      <Page />
    </StrictMode>,
  );
  await openImage();
  expect(warnsOnClose()).toBe(false);
  fireEvent.click(button('Add layer'));
  expect(warnsOnClose()).toBe(true);
  fireEvent(window, new Event('pagehide'));
  await saved();
  app.unmount();
  const restored = render(<Page />);
  await screen.findByLabelText('Canvas');
  expect(revisionOf(call('get_project'))).toMatch(/-0$/);
  expect(button('Layer 2')).toBeDefined();
  expect(button('Undo')).toHaveProperty('disabled', true);
  manage();
  await startProject();
  fillField('Name', 'New scene');
  fireEvent.click(button('Create'));
  await confirm('Replace');
  await saved();
  restored.unmount();
  render(<Page />);
  await vi.waitFor(() => expect(document.title).toContain('New scene'));
  expect(screen.queryByRole('button', { name: 'Layer 2' })).toBeNull();
});

it.each([
  new Uint8Array([255]),
  new TextEncoder().encode(V3_PROJECT),
  new Uint8Array(16 * 1024 * 1024 + 1),
  new TextEncoder().encode(LONG_NAME_PROJECT),
  new TextEncoder().encode(PROJECT_WITH_NUMBERED_IDS),
])('REQ-011 and REQ-027 preserve rejected autosaves for download until explicit deletion %#', async (bytes) => {
  await seedDefaultProject();
  canvasApi();
  const { create } = downloads();
  const app = render(<Page />);
  await openImage();
  const put = IDBObjectStore.prototype.put;
  const calls = vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementationOnce(function (
    this: IDBObjectStore,
    _data,
    key,
  ) {
    return put.call(this, bytes, key);
  });
  fireEvent.click(button('Add layer'));
  fireEvent(window, new Event('pagehide'));
  await saved();
  app.unmount();
  const recovery = render(<Page />);
  fireEvent.click(await screen.findByRole('button', { name: 'Download saved data' }));
  expect(saveProblem()).toMatch(/^Can't open saved data ./);
  const file = create.mock.calls[0][0];
  expect(file.size).toBe(bytes.length);
  expect(new Uint8Array(await file.arrayBuffer()).every((value, index) => value === bytes[index])).toBe(true);
  fireEvent(window, new Event('pagehide'));
  expect(savesOf(calls)).toBe(1);
  recovery.unmount();
  const retry = render(<Page />);
  const erase = await screen.findByRole('button', { name: 'Delete saved data and start fresh' });
  fireEvent.click(erase);
  await vi.waitFor(() => expect(erase.isConnected).toBe(false));
  retry.unmount();
  render(<Page />);
  await screen.findByRole('button', { name: 'New…' });
  expect(screen.queryByRole('button', { name: 'Download saved data' })).toBeNull();
  expect(warnsOnClose()).toBe(false);
  expect(savesOf(calls), 'nothing is saved until a project is created').toBe(1);
});

it('REQ-011 keeps working after a read failure and never overwrites unknown data on retry', async () => {
  await seedDefaultProject();
  canvasApi();
  const first = render(<Page />);
  await openImage();
  const put = vi.spyOn(IDBObjectStore.prototype, 'put');
  fireEvent.click(button('Add layer'));
  fireEvent(window, new Event('pagehide'));
  await saved();
  first.unmount();
  vi.spyOn(indexedDB, 'open').mockImplementationOnce(() => {
    throw new Error('Database access denied');
  });
  render(<Page />);
  await screen.findByText('Database access denied');
  expect(saveProblem()).toBe('Storage unavailable Database access denied');
  fireEvent.click(await screen.findByRole('button', { name: 'New…' }));
  fireEvent.click(within(screen.getByRole('dialog', { name: 'New project' })).getByRole('button', { name: 'Create' }));
  await dialogClosed();
  fireEvent(window, new Event('pagehide'));
  expect(savesOf(put)).toBe(1);
  fireEvent.click(button('Retry'));
  await screen.findByRole('button', { name: 'Download saved data' });
  expect(savesOf(put)).toBe(1);
  fireEvent.click(button('Delete saved data and keep current edits'));
  await saved();
  expect(savesOf(put)).toBe(2);
});
it('REQ-024 and REQ-027 preserve edits on refused or cancelled PNGs and autosave only the confirmed conversion', async () => {
  const { everything } = agent();
  const { canvas } = await workspace();
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 15, clientY: 25 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 15, clientY: 25 });
  manage();
  const before = everything();
  const opener = button('Asset');
  const input = screen.getByLabelText('Project PNG');
  const choose = (file: File) => {
    chooseMenuItem('Import PNG…');
    fireEvent.change(input, { target: { files: [file] } });
  };
  const huge = new File([], 'large.png');
  Object.defineProperty(huge, 'size', { value: 16 * 1024 * 1024 + 1 });
  const read = vi.spyOn(huge, 'arrayBuffer');
  choose(huge);
  expect(read).not.toHaveBeenCalled();
  expect(screen.getByRole('alert').textContent).toMatch(/too large/);
  choose(new File([], 'bad.png'));
  expect((await screen.findByRole('alert')).textContent).toMatch(/corrupt/);
  const source = projectWithImage('', 2, 1, new Uint8Array([0, 0, 0, 0, 10, 20, 30, 255]));
  const [picture] = source.images();
  source.begin(picture, 0, 0, 'pencil', [1, 0], 1);
  source.commit();
  const bytes = source.png(picture, 0);
  source.free();
  const file = new File([new Uint8Array(bytes)], '花.PNG');
  choose(file);
  expect(await screen.findByText('花')).toBeDefined();
  expect(screen.getByText(/2 × 1 px · 2 colors/)).toBeDefined();
  expect(screen.getByText(/first appearance/)).toBeDefined();
  expect(screen.getByLabelText('PNG preview')).toHaveProperty('width', 2);
  expect(screen.getByLabelText('PNG preview').closest('[aria-hidden="true"]')).toBeNull();
  expect(document.querySelectorAll('.cards canvas[aria-hidden="true"]')).toHaveLength(1);
  fireEvent.click(button('Cancel'));
  expect(document.activeElement).toBe(opener);
  expect(everything()).toEqual(before);
  choose(file);
  fireEvent.click(await screen.findByRole('button', { name: 'Open as new project…' }));
  await screen.findByRole('button', { name: 'Replace' });
  const confirmation = within(screen.getByRole('dialog'));
  expect(confirmation.getByRole('heading').textContent).toBe('Replace current project?');
  expect(confirmation.getAllByRole('definition').map(({ textContent }) => textContent)).toEqual(['Untitled', '花']);
  expect([confirmation.queryByLabelText('PNG preview'), confirmation.queryByText(/first appearance/)]).toEqual([
    null,
    null,
  ]);
  expect(document.activeElement).toBe(confirmation.getByRole('button', { name: 'Cancel' }));
  expect(dialogButtons()).toEqual(['Download', 'Cancel', 'Replace (danger)']);
  expect(everything()).toEqual(before);
  await confirm('Replace');
  await saved();
  expect([cardNames(), location.pathname]).toEqual([['花'], '/']);
  expect(await openImage()).toHaveProperty('width', 2);
  cleanup();
  render(<Page />);
  expect(await screen.findByLabelText('Canvas')).toHaveProperty('width', 2);
  expect(document.title).toContain('花');
});

function pngChunk(type: string, data: Uint8Array) {
  const body = Buffer.concat([Buffer.from(type), data]);
  const frame = Buffer.alloc(8);
  frame.writeUInt32BE(data.length, 0);
  frame.writeUInt32BE(crc32(body), 4);
  return Buffer.concat([frame.subarray(0, 4), body, frame.subarray(4)]);
}
function indexedPng(count: number, alpha: number[]) {
  const colors = Uint8Array.from({ length: count * 3 }, (_, i) => (i % 3 ? i % 3 : i / 3));
  return new Uint8Array(
    Buffer.concat([
      Uint8Array.fromHex('89504e470d0a1a0a'),
      pngChunk('IHDR', Uint8Array.fromHex('00000001000000010803000000')),
      pngChunk('PLTE', colors),
      pngChunk('tRNS', Uint8Array.from(alpha)),
      pngChunk('IDAT', deflateSync(new Uint8Array(2))),
      pngChunk('IEND', new Uint8Array()),
    ]),
  );
}
it.each([
  [256, [255], 'Inserted transparency at 0. Indices below 255 shift by +1. Removed unused index 255 #FF0102FF'],
  [3, [255, 0], 'Moved index 1 to 0. Earlier indices shift by +1.'],
])('REQ-024 explains how a %i-color indexed PNG was converted', async (count, alpha, text) => {
  await workspace();
  manage();
  chooseMenuItem('Import PNG…');
  fireEvent.change(screen.getByLabelText('Project PNG'), {
    target: { files: [new File([indexedPng(count, alpha)], 'sprite.png')] },
  });
  await screen.findByLabelText('PNG preview');
  expect(screen.getByText(/index/).textContent?.trim().replace(/\s+/g, ' ')).toBe(text);
  expect(screen.getByText(`· 1 × 1 px · ${count} colors`)).toBeDefined();
});

it('REQ-017 shows the only frame as the one being edited, with what needs more frames disabled', async () => {
  await workspace();
  expect([listedFrames(), selectedFrame()]).toEqual([['1 · 100 ms'], '1']);
  const row = screen.getByRole('region', { name: 'Frames' });
  expect(row.textContent).toContain('1 of 1');
  const controls = [...row.querySelectorAll<HTMLButtonElement | HTMLSelectElement>('button, select')];
  const namesOf = (isDisabled: boolean) =>
    controls
      .filter((control) => control.matches(':disabled') === isDisabled)
      .map((control) => control.ariaLabel ?? control.textContent);
  expect(namesOf(true)).toEqual([
    'Previous frame',
    'Play',
    'Next frame',
    'Move left',
    'Move right',
    'Delete frame',
    'Edit range…',
    'Export sheet…',
  ]);
  expect(namesOf(false)).toEqual([
    'Hide frames',
    'Range',
    'Add frame',
    'Duplicate',
    'Duplicate flipped',
    'Edit duration…',
    'Frames menu',
    'Add range…',
    'Export PNG',
    'Frame 1',
  ]);
  for (const key of ['p', ',', '.']) pressKey(key);
  expect([button('Add frame').matches(':disabled'), selectedFrame()]).toEqual([false, '1']);
});

it('REQ-017 gives the only frame a time that its copy takes over', async () => {
  await openFrames(1);
  await setTime(250);
  expect(listedTimes()).toEqual([250]);
  fireEvent.click(button('Duplicate'));
  expect(listedTimes()).toEqual([250, 250]);
});

it('REQ-017 adds, changes and deletes a range of the only frame', async () => {
  await openFrames(1, [{ name: 'stand', first: 0, last: 0 }]);
  chooseMenuItem('Add range…');
  fillRange('blink', 1, 1);
  fireEvent.click(button('Add range'));
  await dialogClosed();
  fireEvent.change(rangeSelect(), { target: { value: 'stand' } });
  chooseMenuItem('Edit range…');
  fillRange('idle', 1, 1);
  fireEvent.click(button('Save changes'));
  await dialogClosed();
  expect(bandTitles()).toEqual(['idle · 1', 'blink · 1']);
  chooseMenuItem('Edit range…');
  fireEvent.click(button('Delete range'));
  await dialogClosed();
  expect(bandTitles()).toEqual(['blink · 1']);
});

type Seen = { target: Element; isIntersecting: boolean };

function thumbnailObservers() {
  const observers = new Map<object, { report: (entries: Seen[]) => void; targets: Set<Element> }>();
  const hidden = new Set<Element>();
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      constructor(report: (entries: Seen[]) => void) {
        observers.set(this, { report, targets: new Set() });
      }
      observe(target: Element) {
        const observer = observers.get(this);
        observer?.targets.add(target);
        observer?.report([{ target, isIntersecting: !hidden.has(target) }]);
      }
      disconnect() {
        observers.delete(this);
      }
    },
  );
  function scroll(target: Element, isIntersecting: boolean) {
    if (isIntersecting) hidden.delete(target);
    else hidden.add(target);
    for (const { report, targets } of observers.values()) if (targets.has(target)) report([{ target, isIntersecting }]);
  }
  return { observers, scroll };
}

function frameThumbnail(number: number) {
  const found = button(`Frame ${number}`).querySelector('canvas');
  if (!found) throw new Error(`No thumbnail for frame ${number}`);
  return found;
}

function recordPictures() {
  const pictures = new Map<HTMLCanvasElement, Uint8Array>();
  function pictureOf(target: HTMLCanvasElement) {
    const drawn = pictures.get(target);
    return drawn?.length === target.width * target.height ? drawn : new Uint8Array(target.width * target.height);
  }
  vi.mocked(HTMLCanvasElement.prototype.getContext).mockImplementation(function (this: HTMLCanvasElement) {
    return Object.assign(Object.create(null), {
      putImageData: ({ data, width }: ImageData, x: number, y: number) => {
        const picture = pictureOf(this);
        for (let index = 0; index < data.length / 4; index++)
          picture[(y + Math.floor(index / width)) * this.width + x + (index % width)] = data[index * 4 + 3];
        pictures.set(this, picture);
      },
    });
  });
  return (target: HTMLCanvasElement) =>
    target.width ? [...pictureOf(target)].flatMap((alpha, index) => (alpha ? [index] : [])) : 'blank';
}

async function openFrames(count: number, ranges: { name: string; first: number; last: number }[] = []) {
  const thumbnails = thumbnailObservers();
  await workspace();
  manage();
  const painted = recordPictures();
  const source = projectWithImage('Walk', 32, 32, new Uint8Array([0, 0, 0, 0, 24, 24, 24, 255]));
  const project = JSON.parse(new TextDecoder().decode(source.json()));
  source.free();
  const [image] = project.images;
  const ids = Array.from({ length: count }, (_, index) => `00000000-0000-4000-8000-${String(index).padStart(12, '0')}`);
  image.frames = ids.map((id) => ({ ...image.frames[0], id }));
  image.ranges = ranges.map(({ name, first, last }) => ({ name, from: ids[first], to: ids[last] }));
  await openProject(JSON.stringify(project));
  const canvas = await openImage();
  acceptPointers(canvas);
  return { ...thumbnails, canvas, ids, thumbnail: frameThumbnail, painted };
}

function selectedFrame() {
  return screen.queryByRole('button', { name: /^Frame \d/, pressed: true })?.textContent?.split(' ')[0];
}

function listedFrames() {
  return screen.getAllByRole('button', { name: /^Frame \d/ }).map((entry) => entry.textContent);
}

function listedTimes() {
  return listedFrames().map((text) => Number(text?.split(' ')[2]));
}

function bandButtons() {
  return [...(button('Frame 1').parentElement?.querySelectorAll<HTMLElement>('button:not([aria-label])') ?? [])];
}

function bands() {
  return bandButtons().map(({ title, style }) => [title, style.gridRow, style.gridColumn]);
}

function bandTitles() {
  return bands().map(([title]) => title);
}

function rangeSelect() {
  return screen.getByRole<HTMLSelectElement>('combobox', { name: 'Range' });
}

function rangeOptions() {
  return [...rangeSelect().options].map((option) => option.text);
}

function chosenBands() {
  return bandButtons()
    .filter((band) => band.getAttribute('aria-pressed') === 'true')
    .map((band) => band.textContent);
}

function rangesAfter(pressed: string) {
  fireEvent.click(button(pressed));
  return [bandTitles(), chosenBands(), rangeSelect().value];
}

function rangeFields() {
  const [from, through] = ['From', 'Through'].map((label) => screen.getByLabelText<HTMLSelectElement>(label));
  return [
    screen.getByLabelText<HTMLInputElement>('Name').value,
    from.selectedOptions[0].text,
    through.selectedOptions[0].text,
  ];
}

function fillRange(name: string, from: number, through: number) {
  fillField('Name', name);
  for (const [label, number] of [
    ['From', from],
    ['Through', through],
  ] as const) {
    const list = screen.getByLabelText<HTMLSelectElement>(label);
    fireEvent.change(list, { target: { value: list.options[number - 1].value } });
  }
}

function openDurationEdit() {
  fireEvent.click(button('Edit duration…'));
  return screen.getByLabelText<HTMLInputElement>('Duration (ms)');
}

function durationTargets() {
  const dialog = within(screen.getByRole('dialog', { name: 'Edit duration' }));
  return {
    radio: (name: string) => dialog.getByRole<HTMLInputElement>('radio', { name }),
    list: (name: string) => dialog.getByRole<HTMLSelectElement>('combobox', { name }),
    shown: () => [
      ...dialog
        .getAllByRole<HTMLInputElement>('radio')
        .map(({ value, checked, disabled }) => value + (checked ? '*' : '') + (disabled ? ' (disabled)' : '')),
      ...dialog
        .getAllByRole<HTMLSelectElement>('combobox')
        .map(({ selectedOptions: [option], disabled }) => option.text + (disabled ? ' (disabled)' : '')),
    ],
  };
}

async function setTime(milliseconds: number, target = 'Frame', choice?: string) {
  openDurationEdit().valueAsNumber = milliseconds;
  const { radio, list } = durationTargets();
  fireEvent.click(radio(target));
  if (choice) {
    const { options } = list(target);
    fireEvent.change(list(target), { target: { value: [...options].find(({ text }) => text === choice)?.value } });
  }
  fireEvent.click(button('Save changes'));
  await dialogClosed();
}

it('REQ-017 draws on the selected frame only, and shows and exports each frame of an opened project', async () => {
  const { canvas, painted, thumbnail } = await openFrames(2);
  const { create } = downloads();
  const exported = async () => {
    chooseMenuItem('Export PNG');
    const png = new Uint8Array((await create.mock.lastCall?.[0].arrayBuffer()) ?? []);
    const image = core.WasmEditor.importPng('sprite', png).intoEditor();
    const alphas = [...image.rgba(image.images()[0], 0, 0, 0, 32, 1)].filter((_, index) => index % 4 === 3);
    image.free();
    return alphas.flatMap((alpha, column) => (alpha ? [column] : []));
  };
  expect(selectedFrame()).toBe('1');
  dot(canvas, 0);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  expect(screen.getByLabelText('Selection')).toBeDefined();
  fireEvent.click(button('Frame 2'));
  expect(selectedFrame()).toBe('2');
  expect(screen.queryByLabelText('Selection')).toBeNull();
  expect(painted(canvas)).toEqual([]);
  fireEvent.click(button('Pencil'));
  dot(canvas, 3);
  expect(await exported()).toEqual([3]);
  fireEvent.click(button('Frame 1'));
  expect(painted(canvas)).toEqual([0]);
  expect(await exported()).toEqual([0]);
  expect([1, 2].map((number) => painted(thumbnail(number)))).toEqual([[0], [3]]);
});

it('REQ-017 draws rectangles and fills on the selected frame only', async () => {
  const { canvas, painted, thumbnail } = await openFrames(2);
  dot(canvas, 0);
  fireEvent.click(button('Frame 2'));
  fireEvent.click(button('Rectangle'));
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 15, clientY: 25 });
  fireEvent.pointerMove(canvas, { pointerId: 1, clientX: 45, clientY: 45 });
  fireEvent.pointerUp(canvas, { pointerId: 1, clientX: 45, clientY: 45 });
  const pictures = () => [1, 2].map((number) => painted(thumbnail(number)));
  expect(pictures()).toEqual([[0], [0, 1, 2, 3, 32, 35, 64, 65, 66, 67]]);
  fireEvent.click(button('Fill'));
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 25, clientY: 35 });
  expect(pictures()).toEqual([[0], [0, 1, 2, 3, 32, 33, 34, 35, 64, 65, 66, 67]]);
});

it('REQ-017 pastes a block copied from one frame into another', async () => {
  const { canvas, painted } = await openFrames(2);
  dot(canvas, 0);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Copy'));
  fireEvent.click(button('Frame 2'));
  fireEvent.click(button('Paste'));
  fireEvent.keyDown(document, { key: 'Enter' });
  expect(painted(canvas)).toEqual([0]);
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas)]).toEqual(['2', []]);
  fireEvent.click(button('Frame 1'));
  expect(painted(canvas)).toEqual([0]);
});

it('REQ-017 moves, copies, cuts, clears and picks pixels of the selected frame', async () => {
  const { canvas, painted, thumbnail } = await openFrames(2);
  dot(canvas, 0);
  fireEvent.click(button('Frame 2'));
  dot(canvas, 3);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  const after = (...actions: string[]) => {
    for (const action of actions) fireEvent.click(button(action));
    fireEvent.keyDown(document, { key: 'Enter' });
    fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
    return painted(canvas);
  };
  expect(after('Flip horizontal')).toEqual([28]);
  expect(after('Copy', 'Delete')).toEqual([]);
  expect(after('Paste')).toEqual([28]);
  expect(after('Cut')).toEqual([]);
  expect(after('Paste')).toEqual([28]);
  fireEvent.click(button('Color 0'));
  fireEvent.click(button('Color picker'));
  dot(canvas, 28);
  expect(button('Color 1').getAttribute('aria-pressed')).toBe('true');
  expect([1, 2].map((number) => painted(thumbnail(number)))).toEqual([[0], [28]]);
});

it('REQ-017 comma and period stop at the ends and never interrupt typing or a drag', async () => {
  const { canvas } = await openFrames(2);
  chooseMenuItem('Connect…');
  fireEvent.keyDown(screen.getByLabelText('Connection code'), { key: '.' });
  fireEvent.click(button('Cancel'));
  fireEvent.keyDown(document, { key: '.', isComposing: true });
  expect(selectedFrame()).toBe('1');
  const point = { pointerId: 1, clientX: 15, clientY: 25, button: 0 };
  fireEvent.pointerDown(canvas, point);
  fireEvent.keyDown(document, { key: '.' });
  fireEvent.click(button('Frame 2'));
  expect(selectedFrame()).toBe('1');
  fireEvent.pointerUp(canvas, point);
  fireEvent.keyDown(document, { key: '.' });
  fireEvent.keyDown(document, { key: '.' });
  expect(selectedFrame()).toBe('2');
  fireEvent.keyDown(document, { key: ',' });
  expect(selectedFrame()).toBe('1');
});

it('REQ-017 a failed commit keeps a floating edit on its frame and stops what was asked for', async () => {
  const { canvas, waiting } = await openPlayable(2, [{ name: 'walk', first: 0, last: 0 }]);
  fireEvent.click(button('walk · 1'));
  dot(canvas, 0);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Flip horizontal'));
  const commit = vi.spyOn(core.WasmEditor.prototype, 'commit');
  const png = vi.spyOn(core.WasmEditor.prototype, 'png');
  const buttons = [
    'Next frame',
    'Add frame',
    'Duplicate',
    'Duplicate flipped',
    'Move right',
    'Edit duration…',
    'Delete frame',
    'Play',
    'Add layer',
  ];
  const actions = [
    ...buttons.map((name) => () => fireEvent.click(button(name))),
    ...['Export PNG', 'Export sheet…', 'Add range…', 'Edit range…'].map((name) => () => chooseMenuItem(name)),
    () => pressKey('p'),
  ];
  for (const attempt of actions) {
    commit.mockImplementationOnce(() => {
      throw new Error('Cannot commit');
    });
    attempt();
    expect(screen.getByRole('alert').textContent).toBe('Cannot commit');
    expect([selectedFrame(), waiting.size, screen.queryByRole('dialog')]).toEqual(['1', 0, null]);
    expect(screen.getByLabelText('Selection')).toBeDefined();
  }
  expect(png).not.toHaveBeenCalled();
  fireEvent.click(button('Next frame'));
  expect(commit).toHaveBeenCalledTimes(actions.length + 1);
  expect(selectedFrame()).toBe('2');
  expect(screen.queryByLabelText('Selection')).toBeNull();
});

it('REQ-017 moves the selected frame with its picture, keeps it selected and stops at the ends', async () => {
  const { canvas, painted, thumbnail } = await openFrames(3);
  const thumbnails = () => [1, 2, 3].map((number) => painted(thumbnail(number)));
  const isDisabled = (name: string) => button(name).hasAttribute('disabled');
  dot(canvas, 0);
  expect([isDisabled('Move left'), isDisabled('Move right')]).toEqual([true, false]);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Move right'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['2', [0], [[], [0], []]]);
  expect(screen.getByLabelText('Selection')).toBeDefined();
  fireEvent.click(button('Move right'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['3', [0], [[], [], [0]]]);
  expect([isDisabled('Move left'), isDisabled('Move right')]).toEqual([false, true]);
  fireEvent.click(button('Pencil'));
  dot(canvas, 3);
  expect(thumbnails()).toEqual([[], [], [0, 3]]);
  fireEvent.click(button('Undo'));
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['2', [0], [[], [0], []]]);
  fireEvent.click(button('Frame 1'));
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['2', [], [[0], [], []]]);
  fireEvent.click(button('Redo'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['1', [], [[], [0], []]]);
});

it('REQ-017 names the range that keeps a frame from moving out and leaves it in place', async () => {
  await openFrames(3, [{ name: 'walk', first: 0, last: 1 }]);
  fireEvent.click(button('Frame 2'));
  fireEvent.click(button('Move right'));
  expect(screen.getByRole('alert').textContent).toContain('"walk"');
  expect(selectedFrame()).toBe('2');
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
  fireEvent.click(button('Move left'));
  expect(screen.queryByRole('alert')).toBeNull();
  expect(selectedFrame()).toBe('1');
});

it('REQ-017 gives a time to any one frame, any range or every frame, one undo each, and keeps what is chosen', async () => {
  await openFrames(4, [
    { name: 'stand', first: 0, last: 0 },
    { name: 'walk', first: 1, last: 2 },
  ]);
  fireEvent.click(button('Frame 2'));
  await setTime(80);
  expect(listedTimes()).toEqual([100, 80, 100, 100]);
  await setTime(70, 'Frame', '4 · 100 ms');
  expect(listedTimes()).toEqual([100, 80, 100, 70]);
  await setTime(250, 'Range', 'walk · 2–3');
  expect([listedTimes(), selectedFrame(), chosenBands()]).toEqual([[100, 250, 250, 70], '2', []]);
  fireEvent.click(button('stand · 1'));
  await setTime(60, 'All frames');
  expect([listedTimes(), selectedFrame(), chosenBands()]).toEqual([[60, 60, 60, 60], '2', ['stand · 1']]);
  for (const before of [
    [100, 250, 250, 70],
    [100, 80, 100, 70],
    [100, 80, 100, 100],
    [100, 100, 100, 100],
  ]) {
    fireEvent.click(button('Undo'));
    expect(listedTimes()).toEqual(before);
  }
  await setTime(100);
  expect(button('Redo').hasAttribute('disabled')).toBe(false);
});

it('REQ-017 starts from the edited frame and lets only the list of the chosen target be used', async () => {
  await openFrames(3, [
    { name: 'stand', first: 0, last: 0 },
    { name: 'walk', first: 1, last: 2 },
  ]);
  fireEvent.click(button('Frame 2'));
  await setTime(80);
  fireEvent.click(button('walk · 2–3'));
  const input = openDurationEdit();
  const { radio, shown } = durationTargets();
  const atFirst = ['All frames', 'Range', 'Frame*', 'walk · 2–3 (disabled)', '2 · 80 ms'];
  expect([input.value, shown()]).toEqual(['80', atFirst]);
  fireEvent.change(input, { target: { value: '90' } });
  fireEvent.click(radio('Range'));
  expect(shown()).toEqual(['All frames', 'Range*', 'Frame', 'walk · 2–3', '2 · 80 ms (disabled)']);
  fireEvent.click(radio('All frames'));
  expect(shown()).toEqual(['All frames*', 'Range', 'Frame', 'walk · 2–3 (disabled)', '2 · 80 ms (disabled)']);
  expect(input.value).toBe('90');
  fireEvent.click(button('Cancel'));
  expect([openDurationEdit().value, durationTargets().shown()]).toEqual(['80', atFirst]);
});

it('REQ-017 shows that a range could be given a time while there is none', async () => {
  await openFrames(2);
  openDurationEdit();
  expect(durationTargets().shown()).toEqual([
    'All frames',
    'Range (disabled)',
    'Frame*',
    'No ranges (disabled)',
    '1 · 100 ms',
  ]);
});

it('REQ-017 explains a time out of range in the dialog, keeps what was typed and changes nothing', async () => {
  await openFrames(2);
  fireEvent.click(button('Frame 2'));
  const input = openDurationEdit();
  expect(input.value).toBe('100');
  for (const typed of ['0', '60001', '1.5', '']) {
    fireEvent.change(input, { target: { value: typed } });
    fireEvent.click(button('Save changes'));
    expect((await within(screen.getByRole('dialog')).findByRole('alert')).textContent).toContain('from 1 to 60000');
    expect([input.value, listedFrames()[1]]).toEqual([typed, '2 · 100 ms']);
  }
  fireEvent.click(button('Cancel'));
  expect([openDurationEdit().value, screen.queryByRole('alert')]).toEqual(['100', null]);
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
});

it('REQ-017 moves the keys through the menu of the frames, away from the shortcuts of the page', async () => {
  const { waiting } = await openPlayable(2);
  const [opener, items] = [button('Frames menu'), ['Add range…', 'Edit range…', 'Export PNG', 'Export sheet…']];
  expect(
    menuItems(document.querySelector('[role="menu"][aria-label="Frames menu"]') ?? document).map(
      ({ textContent }) => textContent,
    ),
  ).toEqual(items);
  fireEvent.click(opener);
  const seen = ['', 'ArrowDown', 'ArrowDown', 'ArrowDown', 'ArrowUp', 'p', '.'].map((key) => {
    if (key) pressKey(key);
    return document.activeElement?.textContent;
  });
  expect(seen).toEqual([
    'Add range…',
    'Export PNG',
    'Export sheet…',
    'Add range…',
    'Export sheet…',
    'Export sheet…',
    'Export sheet…',
  ]);
  expect([waiting.size, selectedFrame()]).toEqual([0, '1']);
  pressKey('Tab');
  expect(document.activeElement).toBe(opener);
});

it('REQ-017 leaves the keys where frames can be added when the last but one frame is deleted', async () => {
  await openFrames(3);
  const press = () => {
    const pressed = button('Delete frame');
    pressed.focus();
    fireEvent.click(pressed);
    return document.activeElement;
  };
  expect(press()).toBe(button('Delete frame'));
  expect(press()).toBe(button('Add frame'));
});

it('REQ-017 adds or duplicates a frame after the selected one and draws on the new frame', async () => {
  const { canvas, painted, thumbnail } = await openFrames(2);
  const thumbnails = () =>
    screen.getAllByRole('button', { name: /^Frame \d/ }).map((_, i) => painted(thumbnail(i + 1)));
  dot(canvas, 0);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Duplicate'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['2', [0], [[0], [0], []]]);
  expect(screen.queryByLabelText('Selection')).toBeNull();
  fireEvent.click(button('Pencil'));
  dot(canvas, 3);
  fireEvent.click(button('Add frame'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['3', [], [[0], [0, 3], [], []]]);
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['2', [0, 3], [[0], [0, 3], []]]);
  fireEvent.click(button('Undo'));
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['1', [0], [[0], []]]);
  fireEvent.click(button('Redo'));
  expect([selectedFrame(), thumbnails()]).toEqual(['1', [[0], [0], []]]);
});

it('REQ-017 puts a copy of the only frame flipped left to right after it, selects it and takes it back in one undo', async () => {
  const { canvas, painted, thumbnail } = await openFrames(1);
  const thumbnails = () => listedFrames().map((_, index) => painted(thumbnail(index + 1)));
  dot(canvas, 2);
  fireEvent.click(button('Duplicate flipped'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['2', [29], [[2], [29]]]);
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas), thumbnails()]).toEqual(['1', [2], [[2]]]);
  fireEvent.click(button('Redo'));
  expect(thumbnails()).toEqual([[2], [29]]);
});

it('REQ-017 selects the frame before a deleted one, or the first, and keeps it when the deletion is undone', async () => {
  const { canvas, painted } = await openFrames(3);
  for (const [name, column] of [
    ['Frame 1', 1],
    ['Frame 2', 2],
    ['Frame 3', 3],
  ] as const) {
    fireEvent.click(button(name));
    dot(canvas, column);
  }
  fireEvent.click(button('Delete frame'));
  expect([selectedFrame(), painted(canvas), screen.queryByRole('alert')]).toEqual(['2', [2], null]);
  fireEvent.click(button('Frame 1'));
  fireEvent.click(button('Delete frame'));
  expect([selectedFrame(), painted(canvas)]).toEqual(['1', [2]]);
  expect(screen.getByLabelText('Frames').textContent).toContain('1 of 1');
  expect(['Delete frame', 'Move left', 'Move right'].map((name) => button(name).matches(':disabled'))).toEqual([
    true,
    true,
    true,
  ]);
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas)]).toEqual(['2', [2]]);
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas)]).toEqual(['2', [2]]);
  fireEvent.click(button('Frame 3'));
  expect(painted(canvas)).toEqual([3]);
});

it('REQ-017 explains why a frame cannot be added or deleted and keeps the selection', async () => {
  const { canvas } = await openFrames(256);
  fireEvent.click(button('Frame 200'));
  dot(canvas, 0);
  for (const name of ['Add frame', 'Duplicate', 'Duplicate flipped']) {
    fireEvent.click(button(name));
    expect(screen.getByRole('alert').textContent).toContain('Cannot add another frame (256 present) — ');
    expect(selectedFrame()).toBe('200');
  }
  fireEvent.click(button('Locked — Layer 1'));
  fireEvent.click(button('Delete frame'));
  expect(screen.getByRole('alert').textContent).toContain('"Layer 1"');
  expect(selectedFrame()).toBe('200');
  fireEvent.click(button('Locked — Layer 1'));
  fireEvent.click(button('Delete frame'));
  expect(screen.queryByRole('alert')).toBeNull();
  expect(selectedFrame()).toBe('199');
});

it('REQ-017 keeps the picture in reach when the frame list takes room from the viewport', async () => {
  thumbnailObservers();
  const { canvas, frame, box } = await viewport();
  fireEvent.click(button('Hide frames'));
  const start = { clientX: 280, clientY: 300, pointerId: 2, button: 1 };
  fireEvent.pointerDown(canvas, start);
  fireEvent.pointerUp(canvas, { ...start, clientY: 5000 });
  fireEvent.click(button('Show frames'));
  box.height = 400;
  resizeViewport();
  expect(canvas.getBoundingClientRect().top).toBeLessThan(frame.getBoundingClientRect().bottom);
  expect(screen.getByLabelText('Zoom').textContent).toBe('16×');
});

it('REQ-009 fits a picture seen whole to each new viewport size and leaves a partly seen one at its zoom', async () => {
  const { canvas, box } = await viewport();
  const zoom = screen.getByLabelText('Zoom');
  function resize(height: number) {
    box.height = height;
    resizeViewport();
    return [zoom.textContent, canvas.style.top];
  }
  expect(resize(435)).toEqual(['12×', '0px']);
  expect(resize(512)).toEqual(['16×', '0px']);
  resize(576);
  const start = { clientX: 280, clientY: 300, pointerId: 2, button: 1 };
  fireEvent.pointerDown(canvas, start);
  fireEvent.pointerUp(canvas, { ...start, clientY: 333 });
  expect(resize(435)).toEqual(['16×', '33px']);
});

it('REQ-017 Undo and Redo reveal the edited frame but a layer edit keeps the selection', async () => {
  const { canvas, painted } = await openFrames(2);
  dot(canvas, 0);
  fireEvent.click(button('Frame 2'));
  fireEvent.click(button('Add layer'));
  fireEvent.click(button('Undo'));
  expect(selectedFrame()).toBe('2');
  fireEvent.click(button('Undo'));
  expect([selectedFrame(), painted(canvas)]).toEqual(['1', []]);
  fireEvent.click(button('Frame 2'));
  fireEvent.click(button('Redo'));
  expect([selectedFrame(), painted(canvas)]).toEqual(['1', [0]]);
});

it('REQ-017 keeps visible thumbnails on the committed picture and frees the ones scrolled away', async () => {
  const { canvas, painted, thumbnail, scroll, observers } = await openFrames(2);
  const thumbnails = () => [1, 2].map((number) => painted(thumbnail(number)));
  expect(thumbnails()).toEqual([[], []]);
  dot(canvas, 0);
  expect(thumbnails()).toEqual([[0], []]);
  fireEvent.click(button('Visible — Layer 1'));
  expect(thumbnails()).toEqual([[], []]);
  fireEvent.click(button('Visible — Layer 1'));
  expect(thumbnails()).toEqual([[0], []]);
  fireEvent.click(button('Undo'));
  expect(thumbnails()).toEqual([[], []]);
  fireEvent.click(button('Redo'));
  expect(thumbnails()).toEqual([[0], []]);
  scroll(thumbnail(1), false);
  expect(thumbnails()).toEqual(['blank', []]);
  cleanup();
  expect(observers.size).toBe(0);
});

it('REQ-017 shows the committed picture in thumbnails scrolled into view during a drag or a floating edit', async () => {
  const { canvas, painted, thumbnail, scroll } = await openFrames(2);
  dot(canvas, 0);
  const thumbnails = [1, 2].map(thumbnail);
  const hide = () => thumbnails.forEach((target) => scroll(target, false));
  const revealed = () =>
    thumbnails.map((target) => {
      scroll(target, true);
      return painted(target);
    });
  hide();
  fireEvent.pointerDown(canvas, { pointerId: 1, button: 0, clientX: 45, clientY: 25 });
  expect(painted(canvas)).toEqual([0, 3]);
  expect(revealed()).toEqual([[0], []]);
  fireEvent.keyDown(document, { key: 'Escape' });
  hide();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Flip horizontal'));
  expect(painted(canvas)).toEqual([31]);
  expect(revealed()).toEqual([[0], []]);
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(thumbnails.map(painted)).toEqual([[0], []]);
});

it('REQ-017 draws a band over the frames of each range, on separate rows where they overlap', async () => {
  await openFrames(5, [
    { name: 'left', first: 1, last: 2 },
    { name: 'walk', first: 0, last: 3 },
    { name: 'stand', first: 4, last: 4 },
  ]);
  const drawn = [
    ['left · 2–3', '2', '2 / 4'],
    ['walk · 1–4', '1', '1 / 5'],
    ['stand · 5', '1', '5 / 6'],
  ];
  expect(bands()).toEqual(drawn);
  expect(button('Frame 1').style.gridRow).toBe('3');
  fireEvent.click(button('Frame 3'));
  fireEvent.click(button('Move left'));
  expect(bands()).toEqual(drawn);
  fireEvent.click(button('Add frame'));
  expect(bands()[0]).toEqual(['left · 2–4', '2', '2 / 5']);
});

it('REQ-017 scrolls the strip to a chosen range and keeps the edited frame', async () => {
  await openFrames(9, [{ name: 'left', first: 4, last: 7 }]);
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    return new DOMRect(Number(this.textContent?.split(' ')[0]) * 62, 0, 58, 58);
  });
  const strip = button('Frame 1').parentElement;
  expect(rangeOptions()).toEqual(['All frames', 'left']);
  fireEvent.change(rangeSelect(), { target: { value: 'left' } });
  expect([strip?.scrollLeft, selectedFrame()]).toEqual([4 * 62, '1']);
  fireEvent.change(rangeSelect(), { target: { value: '' } });
  expect([strip?.scrollLeft, selectedFrame()]).toEqual([0, '1']);
  expect(button('Undo')).toHaveProperty('disabled', true);
});

it('REQ-017 chooses a range by its band and lets it go by the same band, without scrolling or changing the frame', async () => {
  await openFrames(9, [
    { name: 'left', first: 4, last: 7 },
    { name: 'right', first: 8, last: 8 },
  ]);
  const strip = button('Frame 1').parentElement;
  if (strip) strip.scrollLeft = 130;
  const press = (band: string) => {
    fireEvent.click(button(band), { detail: 1 });
    return [chosenBands(), rangeSelect().value];
  };
  expect(press('left · 5–8')).toEqual([['left · 5–8'], 'left']);
  expect(press('right · 9')).toEqual([['right · 9'], 'right']);
  expect(press('right · 9')).toEqual([[], '']);
  fireEvent.change(rangeSelect(), { target: { value: 'left' } });
  if (strip) strip.scrollLeft = 130;
  expect(chosenBands()).toEqual(['left · 5–8']);
  expect(press('left · 5–8')).toEqual([[], '']);
  expect([strip?.scrollLeft, selectedFrame(), screen.queryByRole('dialog')]).toEqual([130, '1', null]);
  expect(button('Undo')).toHaveProperty('disabled', true);
});

it('REQ-017 adds a range at the edited frame, then changes and deletes the chosen one, one undo each', async () => {
  await openFrames(4, [{ name: 'stand', first: 3, last: 3 }]);
  expect(menuItem('Edit range…')).toHaveProperty('disabled', true);
  fireEvent.click(button('Frame 2'));
  chooseMenuItem('Add range…');
  expect(rangeFields()).toEqual(['', '2', '2']);
  expect(screen.queryByRole('button', { name: 'Delete range' })).toBeNull();
  fillRange('walk', 1, 3);
  fireEvent.click(button('Add range'));
  await dialogClosed();
  expect([bandTitles(), chosenBands(), selectedFrame()]).toEqual([['stand · 4', 'walk · 1–3'], ['walk · 1–3'], '2']);

  chooseMenuItem('Edit range…');
  expect(rangeFields()).toEqual(['walk', '1', '3']);
  fillRange('run', 2, 4);
  fireEvent.click(button('Save changes'));
  await dialogClosed();
  expect([bandTitles(), chosenBands()]).toEqual([['stand · 4', 'run · 2–4'], ['run · 2–4']]);

  chooseMenuItem('Edit range…');
  fireEvent.click(button('Delete range'));
  await dialogClosed();
  expect([bandTitles(), chosenBands(), rangeSelect().value]).toEqual([['stand · 4'], [], '']);
  fireEvent.click(button('Undo'));
  expect(bandTitles()).toEqual(['stand · 4', 'run · 2–4']);
  fireEvent.click(button('run · 2–4'));
  for (const [direction, band] of [
    ['Undo', 'walk · 1–3'],
    ['Redo', 'run · 2–4'],
    ['Undo', 'walk · 1–3'],
  ]) {
    fireEvent.click(button(direction));
    expect([bandTitles(), chosenBands()]).toEqual([['stand · 4', band], [band]]);
  }
  fireEvent.click(button('Undo'));
  expect([bandTitles(), rangeSelect().value]).toEqual([['stand · 4'], '']);
  fireEvent.click(button('Redo'));
  expect(bandTitles()).toEqual(['stand · 4', 'walk · 1–3']);
});

it('REQ-017 forgets a chosen range once it is gone, even when a range takes its name later', async () => {
  await openFrames(2, [{ name: 'walk', first: 0, last: 0 }]);
  rangesAfter('walk · 1');
  chooseMenuItem('Edit range…');
  fillRange('run', 1, 1);
  rangesAfter('Save changes');
  await dialogClosed();
  rangesAfter('Frame 2');
  chooseMenuItem('Add range…');
  fillRange('walk', 2, 2);
  expect(rangesAfter('Add range')).toEqual([['run · 1', 'walk · 2'], ['walk · 2'], 'walk']);
  await dialogClosed();
  expect(rangesAfter('Undo')).toEqual([['run · 1'], [], '']);
  expect(rangesAfter('Undo')).toEqual([['walk · 1'], [], '']);
  expect(rangesAfter('Redo')).toEqual([['run · 1'], [], '']);
  expect(rangesAfter('Redo')).toEqual([['run · 1', 'walk · 2'], [], '']);
});

it('REQ-017 keeps the chosen range while another one is added or deleted before it', async () => {
  await openFrames(2, [
    { name: 'walk', first: 0, last: 0 },
    { name: 'run', first: 1, last: 1 },
  ]);
  fireEvent.click(button('walk · 1'));
  chooseMenuItem('Edit range…');
  fireEvent.click(button('Delete range'));
  await dialogClosed();
  fireEvent.click(button('run · 2'));
  for (const [direction, bandsLeft] of [
    ['Undo', ['walk · 1', 'run · 2']],
    ['Redo', ['run · 2']],
  ] as const) {
    fireEvent.click(button(direction));
    expect([bandTitles(), chosenBands()]).toEqual([bandsLeft, ['run · 2']]);
  }
  chooseMenuItem('Edit range…');
  fireEvent.click(button('Delete range'));
  await dialogClosed();
  expect(chosenBands()).toEqual([]);
  fireEvent.click(button('Undo'));
  expect([bandTitles(), chosenBands(), rangeSelect().value]).toEqual([['run · 2'], [], '']);
});

it('REQ-017 explains a refused range inside the dialog, and cancelling changes nothing', async () => {
  await openFrames(3, [{ name: 'walk', first: 0, last: 1 }]);
  fireEvent.click(button('walk · 1–2'));
  for (const [open, save, [name, from, through], reason, reopened] of [
    ['Edit range…', 'Save changes', ['walk', 3, 2], 'starts after it ends', ['walk', '1', '2']],
    ['Add range…', 'Add range', ['walk', 1, 1], 'already has the name "walk"', ['', '1', '1']],
  ] as const) {
    chooseMenuItem(open);
    fillRange(name, from, through);
    fireEvent.click(button(save));
    expect((await screen.findByRole('alert')).textContent).toContain(reason);
    expect(rangeFields()).toEqual([name, `${from}`, `${through}`]);
    fireEvent.click(button('Cancel'));
    expect(screen.queryByRole('dialog')).toBeNull();
    chooseMenuItem(open);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(rangeFields()).toEqual(reopened);
    fillRange('other', 2, 2);
    fireEvent(screen.getByRole('dialog'), new Event('cancel', { cancelable: true }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect([bandTitles(), chosenBands()]).toEqual([['walk · 1–2'], ['walk · 1–2']]);
    expect(button('Undo')).toHaveProperty('disabled', true);
  }
});

it('REQ-017 lets a frame that ended a range be deleted once its ends are changed', async () => {
  await openFrames(3, [{ name: 'walk', first: 0, last: 1 }]);
  fireEvent.click(button('Delete frame'));
  expect(screen.getByRole('alert').textContent).toContain('"walk"');
  fireEvent.click(button('walk · 1–2'));
  chooseMenuItem('Edit range…');
  fillRange('walk', 2, 3);
  fireEvent.click(button('Save changes'));
  expect(screen.queryByRole('alert')).toBeNull();
  fireEvent.click(button('Delete frame'));
  expect(bandTitles()).toEqual(['walk · 1–2']);
});

it.each(['Add range…', 'Edit range…'])('REQ-017 applies a floating edit before %s opens', async (open) => {
  const { canvas, painted } = await openFrames(2, [{ name: 'walk', first: 0, last: 0 }]);
  fireEvent.click(button('walk · 1'));
  dot(canvas, 0);
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Flip horizontal'));
  chooseMenuItem(open);
  fillRange('run', 1, 2);
  fireEvent.click(button(open === 'Add range…' ? 'Add range' : 'Save changes'));
  expect(bandTitles()).toContain('run · 1–2');
  fireEvent.click(button('Undo'));
  expect([bandTitles(), painted(canvas)]).toEqual([['walk · 1'], [31]]);
  fireEvent.click(button('Undo'));
  expect(painted(canvas)).toEqual([0]);
});

function animationFrames() {
  const waiting = new Map<number, FrameRequestCallback>();
  let requests = 0;
  let nowMs = 5000.25;
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    waiting.set(++requests, callback);
    return requests;
  });
  vi.stubGlobal('cancelAnimationFrame', (request: number) => waiting.delete(request));
  return {
    waiting,
    pass(milliseconds: number) {
      nowMs += milliseconds;
      const due = [...waiting.values()];
      waiting.clear();
      act(() => due.forEach((callback) => callback(nowMs)));
    },
  };
}

async function openPlayable(count: number, ranges: Parameters<typeof openFrames>[1] = [], durationsMs: number[] = []) {
  const frames = await openFrames(count, ranges);
  for (const [index, milliseconds] of durationsMs.entries()) {
    fireEvent.click(button(`Frame ${index + 1}`));
    await setTime(milliseconds);
  }
  if (durationsMs.length) fireEvent.click(button('Frame 1'));
  return { ...frames, ...animationFrames() };
}

function played() {
  return screen.queryByText(/^Playing \d/)?.textContent;
}

function playingThumbnail() {
  return document.querySelector('[data-playing]')?.getAttribute('aria-label');
}

function pressKey(key: string, init: KeyboardEventInit = {}) {
  return fireEvent.keyDown(document.activeElement ?? document, { key, ...init });
}

describe('REQ-017 playback', () => {
  it('shows each frame for its time, repeats, and catches up after late drawing without carrying the delay', async () => {
    const { canvas, painted, pass } = await openPlayable(3, [], [120, 80, 1]);
    fireEvent.click(button('Frame 3'));
    dot(canvas, 7);
    fireEvent.click(button('Play'));
    expect([played(), painted(canvas)]).toEqual(['Playing 1 / 3', []]);
    pass(40);
    const seen = [119, 1, 79, 1, 1, 120 + 80, 1, 201 * 50 + 120, 80].map((milliseconds) => {
      pass(milliseconds);
      return [played()?.split(' ')[1], painted(canvas)];
    });
    expect(seen).toEqual([
      ['1', []],
      ['2', []],
      ['2', []],
      ['3', [7]],
      ['1', []],
      ['3', [7]],
      ['1', []],
      ['2', []],
      ['3', [7]],
    ]);
  });

  it('plays the chosen range only, both ends included, including one frame and overlaps', async () => {
    const { pass } = await openPlayable(5, [
      { name: 'walk', first: 1, last: 3 },
      { name: 'run', first: 2, last: 4 },
      { name: 'stand', first: 3, last: 3 },
    ]);
    const steps = (name: string) => {
      fireEvent.change(rangeSelect(), { target: { value: name } });
      fireEvent.click(button('Play'));
      const shown = [0, 100, 100, 100].map((milliseconds) => {
        pass(milliseconds);
        return played();
      });
      fireEvent.click(button('Stop'));
      return shown.map((text) => Number(text?.split(' ')[1]));
    };
    expect([steps('walk'), steps('run'), steps('stand'), steps('')]).toEqual([
      [2, 3, 4, 2],
      [3, 4, 5, 3],
      [4, 4, 4, 4],
      [1, 2, 3, 4],
    ]);
  });

  it('marks the playing frame apart from the edited one, and returns to it when stopped', async () => {
    const { canvas, painted, pass, waiting } = await openPlayable(3);
    fireEvent.click(button('Frame 3'));
    dot(canvas, 4);
    fireEvent.click(button('Play'));
    pass(0);
    pass(100);
    expect([selectedFrame(), playingThumbnail(), screen.getByText('Editing frame 3')]).toEqual([
      '3',
      'Frame 2',
      expect.anything(),
    ]);
    dot(canvas, 9);
    fireEvent.click(button('Stop'));
    expect([selectedFrame(), playingThumbnail(), played(), painted(canvas), waiting.size]).toEqual([
      '3',
      undefined,
      undefined,
      [4],
      0,
    ]);
    expect(screen.getByRole('region', { name: 'Frames' }).textContent).toContain('3 of 3');
  });

  it('refuses edits, frame and tool changes from buttons, keys and the canvas, but still zooms and pans', async () => {
    const tools = agent();
    const { canvas, pass } = await openPlayable(3, [{ name: 'walk', first: 0, last: 2 }]);
    fireEvent.click(button('walk · 1–3'));
    dot(canvas, 4);
    dot(canvas, 5);
    fireEvent.click(button('Undo'));
    fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
    fireEvent.keyDown(document, { key: 'c', ctrlKey: true });
    const before = tools.everything();
    fireEvent.click(button('Play'), { detail: 1 });
    pass(0);
    const available = [...document.querySelectorAll<HTMLButtonElement>('main button')].filter(
      (entry) => !entry.matches(':disabled'),
    );
    expect(available.map((entry) => entry.textContent || entry.title)).toEqual([
      'Zoom out (-)',
      'Zoom in (+)',
      'Reset',
      'Hide side panel',
      'Layers',
      'Console check',
      'Hide frames',
      'Stop (P)',
      'Frames menu',
      'Export PNG',
      'Export sheet…',
    ]);
    expect(rangeSelect().disabled).toBe(true);
    for (const [key, init] of [
      ['z', { ctrlKey: true }],
      ['y', { ctrlKey: true }],
      ['x', { ctrlKey: true }],
      ['v', { ctrlKey: true }],
      ['Delete', {}],
      ['ArrowRight', {}],
      ['.', {}],
      ['l', {}],
    ] as const)
      pressKey(key, init);
    dot(canvas, 9);
    expect(played()).toBe('Playing 1 / 3');
    const zoom = screen.getByLabelText('Zoom').textContent;
    pressKey('+');
    expect(screen.getByLabelText('Zoom').textContent).not.toBe(zoom);
    vi.spyOn(screen.getByLabelText('Viewport'), 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 640, 576));
    const left = canvas.style.left;
    pressKey(' ');
    fireEvent.pointerDown(canvas, { button: 0, pointerId: 1, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(canvas, { pointerId: 1, clientX: -50, clientY: 0 });
    fireEvent.pointerUp(canvas, { pointerId: 1, clientX: -50, clientY: 0 });
    expect(canvas.style.left).not.toBe(left);
    const top = canvas.style.top;
    fireEvent.wheel(canvas, { deltaY: 30 });
    expect(canvas.style.top).not.toBe(top);
    pass(100);
    expect(played()).toBe('Playing 2 / 3');
    pressKey('Escape');
    expect(tools.everything()).toEqual(before);
    expect([selectedFrame(), button('Pencil').getAttribute('aria-pressed')]).toEqual(['1', 'false']);
    expect(screen.getByLabelText('Selection')).toBeDefined();
    expect([button('Undo'), button('Redo')].map((entry) => entry.matches(':disabled'))).toEqual([false, false]);
  });

  it('starts and stops with P, ignoring its repeats, and stops with Escape, leaving nothing scheduled', async () => {
    const { pass, waiting } = await openPlayable(2);
    for (const stop of ['p', 'Escape', 'P']) {
      pressKey('p');
      pass(0);
      pressKey('p', { repeat: true });
      expect([played(), waiting.size]).toEqual(['Playing 1 / 2', 1]);
      pressKey(stop);
      expect([played(), waiting.size]).toEqual([undefined, 0]);
    }
    pressKey('p', { ctrlKey: true });
    pressKey('p', { isComposing: true });
    chooseMenuItem('Connect…');
    screen.getByLabelText('Connection code').focus();
    pressKey('p');
    fireEvent.click(button('Cancel'));
    chooseMenuItem('Add range…');
    pressKey('p');
    fireEvent.click(button('Cancel'));
    expect([played(), waiting.size]).toEqual([undefined, 0]);
  });

  it('stops when the page is hidden, does not resume, and stops before a file is handled', async () => {
    const { pass, waiting } = await openPlayable(2);
    const { names } = downloads();
    fireEvent.click(button('Play'));
    pass(0);
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    fireEvent(document, new Event('visibilitychange'));
    visibility.mockReturnValue('visible');
    fireEvent(document, new Event('visibilitychange'));
    expect([played(), waiting.size]).toEqual([undefined, 0]);
    visibility.mockRestore();
    fireEvent.click(button('Play'));
    pass(0);
    expect(waiting.size).toBe(1);
    chooseMenuItem('Export PNG');
    expect([played(), waiting.size, names]).toEqual([undefined, 0, ['Walk.png']]);
  });

  it('stays stopped when the next frame is due before the stop has been drawn', async () => {
    const { pass, waiting } = await openPlayable(2);
    fireEvent.click(button('Play'));
    pass(0);
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    act(() => {
      document.dispatchEvent(new Event('visibilitychange'));
      pass(100);
    });
    pass(100);
    expect([played(), waiting.size]).toEqual([undefined, 0]);
  });

  it('leaves nothing scheduled when another project replaces the playing one or the page is taken away', async () => {
    const { pass, waiting } = await openPlayable(2);
    pressKey('p');
    pass(0);
    expect(waiting.size).toBe(1);
    manage();
    expect(waiting.size).toBe(0);
    await openProject(PROJECT_WITH_UUIDS);
    await openImage();
    fireEvent.click(button('Add frame'));
    pressKey('p');
    pass(0);
    expect([played(), waiting.size]).toEqual(['Playing 1 / 2', 1]);
    cleanup();
    expect(waiting.size).toBe(0);
  });

  it('settles a floating edit before playing, and does not play while the pointer draws', async () => {
    const { canvas, painted, waiting } = await openPlayable(2);
    dot(canvas, 0);
    fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
    fireEvent.click(button('Flip horizontal'));
    pressKey('p');
    expect(played()).toBe('Playing 1 / 2');
    pressKey('p');
    expect(painted(canvas)).toEqual([31]);
    fireEvent.click(button('Undo'));
    expect(painted(canvas)).toEqual([0]);
    fireEvent.click(button('Pencil'));
    fireEvent.pointerDown(canvas, { button: 0, pointerId: 1, clientX: 3, clientY: 0 });
    pressKey('p');
    expect([played(), waiting.size]).toEqual([undefined, 0]);
  });

  it('plays with P right after a range is chosen by pointer, and leaves the list to those who use its keys', async () => {
    await openPlayable(3, [{ name: 'walk', first: 1, last: 2 }]);
    const list = rangeSelect();
    list.focus();
    fireEvent.keyDown(list, { key: 'ArrowDown' });
    fireEvent.change(list, { target: { value: 'walk' } });
    expect(document.activeElement).toBe(list);
    expect(pressKey('p')).toBe(true);
    expect(played()).toBeUndefined();

    fireEvent.pointerDown(list);
    fireEvent.change(list, { target: { value: '' } });
    fireEvent.pointerDown(list);
    fireEvent.change(list, { target: { value: 'walk' } });
    expect(document.activeElement).toBe(screen.getByLabelText('Viewport'));
    pressKey('p');
    expect(played()).toBe('Playing 2 / 3');
  });

  it('plays with P right after a band is pressed, by pointer or by key', async () => {
    await openPlayable(3, [{ name: 'walk', first: 1, last: 2 }]);
    fireEvent.click(button('walk · 2–3'), { detail: 1 });
    pressKey('p');
    expect(played()).toBe('Playing 2 / 3');
    pressKey('p');
    button('walk · 2–3').focus();
    fireEvent.click(button('walk · 2–3'));
    pressKey('p');
    expect(played()).toBe('Playing 1 / 3');
  });
});

function columns() {
  return screen.getByLabelText<HTMLInputElement>('Columns');
}

function sheetPreview() {
  return screen.queryByLabelText<HTMLCanvasElement>('Sheet preview');
}

function sheetSummary() {
  return screen.queryByText(/ × .* rows? · /)?.textContent;
}

async function unzipped(blob: Blob | undefined) {
  const zip = new Uint8Array((await blob?.arrayBuffer()) ?? []);
  const { 'sheet.png': png, 'sheet.json': json, ...others } = unzipSync(zip);
  expect(others).toEqual({});
  expect(Buffer.from(zip).includes(Buffer.from(png))).toBe(true);
  const coordinates = JSON.parse(new TextDecoder().decode(json));
  const picture = core.WasmEditor.importPng('sprite', png).intoEditor();
  const [only] = picture.images();
  const size = [picture.width(only), picture.height(only)];
  const cells = coordinates.frames.map(({ frame }: { frame: Record<'x' | 'y' | 'w' | 'h', number> }) =>
    [...picture.rgba(only, 0, frame.x, frame.y, frame.w, frame.h)].flatMap((value, index) =>
      index % 4 === 3 && value ? [(index - 3) / 4] : [],
    ),
  );
  picture.free();
  return { coordinates, size, cells };
}

describe('REQ-018 Export sheet', () => {
  it('downloads every frame as a PNG and its coordinates in one ZIP, whatever range is chosen', async () => {
    const tools = agent();
    const { canvas, pass } = await openPlayable(3, [{ name: '歩く', first: 1, last: 2 }], [120, 80, 1]);
    const { names, create } = downloads();
    for (const [index, column] of [4, 7, 9].entries()) {
      fireEvent.click(button(`Frame ${index + 1}`));
      dot(canvas, column);
    }
    fireEvent.click(button('Undo'));
    fireEvent.click(button('歩く · 2–3'));
    const before = tools.everything();
    chooseMenuItem('Export sheet…');
    expect(screen.getByRole('dialog').textContent).toContain('3 frames · 32 × 32 px each');
    expect(screen.getByRole('dialog').textContent).toContain('Walk.zip · PNG + JSON');
    expect(columns().value).toBe('');
    fireEvent.change(columns(), { target: { value: '2' } });
    expect(sheetSummary()).toBe('2 columns × 2 rows · 64 × 64 px');
    fireEvent.click(button('Export ZIP'));
    pass(0);
    await vi.waitFor(() => expect(names).toEqual(['Walk.zip']));
    expect(screen.queryByRole('dialog')).toBeNull();
    const { coordinates, size, cells } = await unzipped(create.mock.lastCall?.[0]);
    expect([size, cells]).toEqual([
      [64, 64],
      [[4], [7], []],
    ]);
    expect(coordinates.frames.map(({ duration }: { duration: number }) => duration)).toEqual([120, 80, 1]);
    expect(coordinates.meta).toMatchObject({
      image: 'sheet.png',
      size: { w: 64, h: 64 },
      frameTags: [{ name: '歩く', from: 1, to: 2, direction: 'forward' }],
    });
    expect(tools.everything()).toEqual(before);
    expect([button('Undo'), button('Redo')].map((entry) => entry.matches(':disabled'))).toEqual([false, false]);
  });

  it('shows the arrangement of each number of columns and the reason of the core for one it refuses', async () => {
    const { canvas, painted } = await openFrames(3);
    for (const [index, column] of [4, 7, 9].entries()) {
      fireEvent.click(button(`Frame ${index + 1}`));
      dot(canvas, column);
    }
    const png = vi.spyOn(core.WasmEditor.prototype, 'sheetFiles');
    chooseMenuItem('Export sheet…');
    const oneRow = [4, 32 + 7, 64 + 9];
    for (const [typed, shown, width, height, dots] of [
      ['', '3 columns × 1 row · 96 × 32 px', 96, 32, oneRow],
      ['1', '1 column × 3 rows · 32 × 96 px', 32, 96, [4, 32 * 32 + 7, 64 * 32 + 9]],
      ['3', '3 columns × 1 row · 96 × 32 px', 96, 32, oneRow],
      [' 2 ', '2 columns × 2 rows · 64 × 64 px', 64, 64, [4, 32 + 7, 32 * 64 + 9]],
      ['  ', '3 columns × 1 row · 96 × 32 px', 96, 32, oneRow],
    ] as const) {
      fireEvent.change(columns(), { target: { value: typed } });
      const sheet = sheetPreview();
      expect([sheetSummary(), sheet?.width, sheet?.height, sheet && painted(sheet)]).toEqual([
        shown,
        width,
        height,
        dots,
      ]);
      expect([button('Export ZIP').matches(':disabled'), screen.queryByRole('alert')]).toEqual([false, null]);
    }
    for (const typed of ['0', '4', '-1', '1.5', 'two']) {
      fireEvent.change(columns(), { target: { value: typed } });
      expect(screen.getByRole('alert').textContent).toContain('from 1 to 3');
      expect([sheetSummary(), sheetPreview(), button('Export ZIP').matches(':disabled')]).toEqual([
        undefined,
        null,
        true,
      ]);
    }
    expect(png).not.toHaveBeenCalled();
  });

  it('refuses columns that make the sheet too large, with a number that fits', async () => {
    await openFrames(130);
    chooseMenuItem('Export sheet…');
    expect(sheetSummary()).toBe('128 columns × 2 rows · 4096 × 64 px');
    fireEvent.change(columns(), { target: { value: '129' } });
    expect(screen.getByRole('alert').textContent).toContain('128 columns');
    expect(button('Export ZIP')).toHaveProperty('disabled', true);
  });

  it('shows that it is exporting before the work begins, and cannot be started twice', async () => {
    const { pass } = await openPlayable(2);
    const { names } = downloads();
    const files = vi.spyOn(core.WasmEditor.prototype, 'sheetFiles');
    chooseMenuItem('Export sheet…');
    fireEvent.click(button('Export ZIP'));
    expect([button('Exporting…'), columns()].map((entry) => entry.matches(':disabled'))).toEqual([true, true]);
    fireEvent.click(button('Exporting…'));
    fireEvent.submit(columns());
    expect(files).not.toHaveBeenCalled();
    pass(0);
    expect(files).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(names).toEqual(['Walk.zip']));
    expect(files).toHaveBeenCalledTimes(1);
    chooseMenuItem('Export sheet…');
    expect([columns().value, button('Export ZIP').matches(':disabled')]).toEqual(['', false]);
  });

  it.each(['Cancel', 'Escape'])('writes nothing on %s, even after exporting was asked for', async (way) => {
    const { pass, waiting } = await openPlayable(2);
    const { names } = downloads();
    const files = vi.spyOn(core.WasmEditor.prototype, 'sheetFiles');
    for (const isAsked of [false, true]) {
      chooseMenuItem('Export sheet…');
      fireEvent.change(columns(), { target: { value: '1' } });
      if (isAsked) fireEvent.click(button('Export ZIP'));
      if (way === 'Cancel') fireEvent.click(button('Cancel'));
      else fireEvent(screen.getByRole('dialog'), new Event('cancel', { cancelable: true }));
      expect([screen.queryByRole('dialog'), waiting.size]).toEqual([null, 0]);
      pass(0);
    }
    chooseMenuItem('Export sheet…');
    fireEvent.click(button('Export ZIP'));
    pass(0);
    cleanup();
    await new Promise((resolve) => setTimeout(resolve));
    expect([names, files.mock.calls]).toEqual([[], []]);
  });

  it('keeps the dialog open with the reason when the export fails, and can be tried again', async () => {
    const { pass } = await openPlayable(2);
    const { names } = downloads();
    const files = vi.spyOn(core.WasmEditor.prototype, 'sheetFiles');
    chooseMenuItem('Export sheet…');
    for (const next of [() => fillField('Columns', '1'), () => fireEvent.click(button('Export ZIP'))]) {
      files.mockImplementationOnce(() => {
        throw new Error('no memory');
      });
      fireEvent.click(button('Export ZIP'));
      pass(0);
      expect((await screen.findByRole('alert')).textContent).toBe('no memory');
      next();
      expect(screen.queryByRole('alert')).toBeNull();
    }
    pass(0);
    await vi.waitFor(() => expect(names).toEqual(['Walk.zip']));
  });

  it('stops playback and settles a floating edit first', async () => {
    const { canvas, painted, waiting } = await openPlayable(2);
    fireEvent.click(button('Play'));
    chooseMenuItem('Export sheet…');
    expect([played(), waiting.size, screen.queryByRole('dialog') !== null]).toEqual([undefined, 0, true]);
    fireEvent.click(button('Cancel'));
    dot(canvas, 0);
    fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
    fireEvent.click(button('Flip horizontal'));
    chooseMenuItem('Export sheet…');
    const sheet = sheetPreview();
    expect(sheet && painted(sheet)).toEqual([31]);
    fireEvent.click(button('Cancel'));
    fireEvent.pointerDown(canvas, { button: 0, pointerId: 1, clientX: 15, clientY: 25 });
    expect(button('Frames menu')).toHaveProperty('disabled', true);
  });

  it('says that layers and colors belong to every frame only while there are several', async () => {
    await openFrames(2);
    for (const name of ['Layers · all frames', 'Palette · all frames']) {
      expect(screen.getByRole('group', { name })).toBeDefined();
    }
    fireEvent.click(button('Delete frame'));
    for (const name of ['Layers', 'Palette']) expect(screen.getByRole('group', { name })).toBeDefined();
  });
});

function cards() {
  return screen.getAllByRole('link', { name: / px · / }).map((link) => [link.textContent, link.getAttribute('href')]);
}

describe('REQ-033 pages', () => {
  it('starts with the images of the project and opens one at its own address', async () => {
    await seedDefaultProject();
    const { call } = agent();
    canvasApi();
    render(<Page />);
    await screen.findByText('1 image');
    expect(shownProject()).toBe('Untitled');
    const [[text, href]] = cards();
    expect([text, screen.queryByLabelText('Canvas')]).toEqual(['Image 132 × 32 px · 1 frame', null]);
    expect(document.title).toBe('Untitled – chiyogami');
    await openImage();
    expect(document.title).toBe('Image 1 – Untitled – chiyogami');
    expect(location.pathname).toBe(href);
    expect(href).toMatch(/^\/images\/[0-9a-f-]{36}$/);
    expect(screen.getByRole('banner').textContent).toMatch(/^☰Untitled\/Image 132 × 32 px/);
    for (const name of ['Project', 'Asset']) expect(screen.queryByRole('button', { name })).toBeNull();
    expect(call('get_project').isError).toBe(false);
  });

  it('keeps the project, its revision, the page tools and the connection by link, back and forward', async () => {
    const disconnect = vi.fn();
    const connect = vi.spyOn(bridge, 'connectBridge').mockReturnValue(disconnect);
    const { signals, call } = agent();
    const { canvas } = await workspace();
    const free = vi.spyOn(core.WasmEditor.prototype, 'free');
    dot(canvas, 0);
    chooseMenuItem('Connect…');
    fireEvent.change(screen.getByLabelText('Connection code'), { target: { value: '1-f00d' } });
    fireEvent.click(button('Connect'));
    act(() => connect.mock.calls[0]?.[2].onOpen());
    const facts = () => {
      const { name, revision, images } = call('get_project').answer;
      return { name, revision, images, pixels: call('preview_image').image };
    };
    const before = facts();
    const address = location.pathname;
    const moves = [
      manage,
      () => act(() => history.back()),
      () => act(() => history.back()),
      () => act(() => history.forward()),
      manage,
    ];
    for (const [index, move] of moves.entries()) {
      move();
      await vi.waitFor(() => expect(location.pathname).toBe(index % 2 ? address : '/'));
      await vi.waitFor(() => expect(screen.queryByLabelText('Canvas') !== null).toBe(index % 2 === 1));
      expect(facts()).toEqual(before);
      expect(screen.getByText('MCP Connected')).toBeDefined();
      expect(menuItem('Disconnect')).toHaveProperty('disabled', false);
    }
    expect([connect.mock.calls.length, disconnect.mock.calls.length, free.mock.calls.length]).toEqual([1, 0, 0]);
    expect(signals.map((signal) => signal.aborted)).toEqual(READING_TOOLS.map(() => false));
    await saved();
  });

  it('opens the image of a reloaded address with what was saved', async () => {
    const { canvas } = await workspace();
    dot(canvas, 0);
    fireEvent(window, new Event('pagehide'));
    await saved();
    const address = location.pathname;
    cleanup();
    const { everything } = agent();
    render(<Page />);
    await screen.findByLabelText('Canvas');
    expect(location.pathname).toBe(address);
    expect(everything()[1].answer.rows).toContain(`01${'00'.repeat(31)}`);
  });

  it.each([
    ['/images/00000000-0000-4000-8000-000000000000', 'This project has no image at that address.'],
    ['/%69mages/00000000-0000-4000-8000-000000000000', 'This project has no image at that address.'],
    ['/maps/00000000-0000-4000-8000-000000000000', 'This project has no map at that address.'],
    ['/index.html', undefined],
    ['/maps', undefined],
  ])('shows the images instead of %s', async (address, notice) => {
    await seedDefaultProject();
    canvasApi();
    history.replaceState(null, '', address);
    const { length } = history;
    render(<Page />);
    await screen.findByText('1 image');
    expect([location.pathname, history.length]).toEqual(['/', length]);
    expect(screen.queryByRole('alert')?.textContent).toBe(notice);
    if (notice) {
      fireEvent.click(dismissal(notice));
      expect(screen.queryByRole('alert')).toBeNull();
    }
    await openImage();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('redirects an edit address to the empty screen when no project is open', async () => {
    canvasApi();
    history.replaceState(null, '', '/images/00000000-0000-4000-8000-000000000000');
    render(<Page />);
    await screen.findByRole('button', { name: 'New…' });
    expect(location.pathname).toBe('/');
    expect(screen.getByRole('alert').textContent).toBe('This project has no image at that address.');
  });

  it.each([
    ['back', '/?earlier', () => history.back()],
    ['forward', '/?later', () => history.forward()],
  ])('stops telling about a missing image once the browser goes %s to the images', async (_way, there, go) => {
    await seedDefaultProject();
    canvasApi();
    const address = '/images/00000000-0000-4000-8000-000000000000';
    history.replaceState(null, '', '/?earlier');
    history.pushState(null, '', address);
    history.pushState(null, '', '/?later');
    render(<Page />);
    await screen.findByText('1 image');
    act(() => history.back());
    await vi.waitFor(() => expect(location.pathname + location.search).toBe('/'));
    expect(screen.getByRole('alert').textContent).toBe('This project has no image at that address.');
    act(go);
    await vi.waitFor(() => expect(location.search).toBe(there.slice(1)));
    await vi.waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    expect(shownProject()).toBe('Untitled');
  });

  it('stays on the management page after a new project or opened file', async () => {
    await workspace();
    manage();
    await startProject();
    fillField('Name', '');
    fireEvent.click(button('Create'));
    await confirm('Replace');
    expect([shownProject(), location.pathname, document.title]).toEqual(['(unnamed)', '/', '(unnamed) – chiyogami']);
    await openProject(PROJECT_WITH_UUIDS);
    expect([shownProject(), location.pathname, document.title]).toEqual(['Star', '/', 'Star – chiyogami']);
    expect(cards()).toEqual([['Image 11 × 1 px · 1 frame', '/images/e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4']]);
  });

  it('shows the committed picture of the first frame on the card, also after the project is replaced', async () => {
    const { painted } = await openFrames(2);
    const thumbnail = () => {
      const [picture] = document.querySelectorAll<HTMLCanvasElement>('.cards canvas');
      return [picture.width, painted(picture)];
    };
    const canvas = screen.getByLabelText<HTMLCanvasElement>('Canvas');
    dot(canvas, 5);
    fireEvent.click(button('Frame 2'));
    dot(canvas, 9);
    manage();
    expect(thumbnail()).toEqual([32, [5]]);
    expect(cards()[0][0]).toBe('Image 132 × 32 px · 2 frames');
    const sameSize = projectWithImage('Blank', 32, 32, new Uint8Array([0, 0, 0, 0, 24, 24, 24, 255]));
    sameSize.begin(sameSize.images()[0], 0, 0, 'pencil', [7, 0], 1);
    sameSize.commit();
    await openProject(new TextDecoder().decode(sameSize.json()));
    sameSize.free();
    expect(thumbnail()).toEqual([32, [7]]);
    await openProject(PROJECT_WITH_UUIDS);
    expect(thumbnail()).toEqual([1, []]);
  });

  it.each(['New…', 'Open…', 'Rename…', 'Import PNG…'])(
    'drops the reason an unreadable file was refused when %s starts',
    async (name) => {
      await workspace();
      manage();
      fireEvent.change(screen.getByLabelText('Project JSON'), { target: { files: [new File(['{'], 'bad.json')] } });
      await screen.findByRole('alert');
      chooseMenuItem(name);
      expect(screen.queryByRole('alert')).toBeNull();
      await act(async () => {});
    },
  );

  it.each([
    ['Download', 'json', 'Untitled.chiyogami.json'],
    ['Export PNG', 'png', 'Untitled.png'],
  ] as const)('drops the reason %s failed once it succeeds', async (name, output, file) => {
    const { names } = downloads();
    await workspace();
    if (name === 'Download') manage();
    vi.spyOn(core.WasmEditor.prototype, output).mockImplementationOnce(() => {
      throw new Error('Out of memory');
    });
    const save = () => chooseMenuItem(name);
    save();
    expect([screen.getByRole('alert').textContent, names]).toEqual(['Out of memory', []]);
    save();
    expect([screen.queryByRole('alert'), names]).toEqual([null, [file]]);
  });

  it.each([
    ['the link', () => fireEvent.click(screen.getByRole('link', { name: 'chiyogami' })), ''],
    ['the browser back', () => act(() => history.back()), '?earlier'],
  ])('keeps telling why the app did not start after %s', async (_way, go, there) => {
    history.replaceState(null, '', '/?earlier');
    history.pushState(null, '', '/?failed');
    vi.spyOn(core, 'loadCore').mockRejectedValueOnce(new Error('Wasm is blocked'));
    render(<Page />);
    await screen.findByText('Wasm is blocked');
    go();
    await vi.waitFor(() => expect(location.search).toBe(there));
    await act(async () => {});
    expect([screen.queryByRole('alert')?.textContent, screen.queryByRole('status')]).toEqual(['Wasm is blocked', null]);
  });

  it.each(['Download', 'Replace', 'Cancel', 'Escape'])(
    'tells in the confirmation why saving failed there, until %s',
    async (next) => {
      const { names } = downloads();
      await workspace();
      manage();
      await startProject();
      fireEvent.click(button('Create'));
      const dialog = within(screen.getByRole('dialog'));
      vi.spyOn(core.WasmEditor.prototype, 'json').mockImplementationOnce(() => {
        throw new Error('Out of memory');
      });
      fireEvent.click(dialog.getByRole('button', { name: 'Download' }));
      expect(screen.getAllByRole('alert')).toEqual([dialog.getByRole('alert')]);
      expect([dialog.getByRole('alert').textContent, names]).toEqual(['Out of memory', []]);
      if (next === 'Escape') fireEvent(screen.getByRole('dialog'), new Event('cancel', { cancelable: true }));
      else if (next === 'Replace') await confirm(next);
      else fireEvent.click(dialog.getByRole('button', { name: next }));
      expect(screen.queryByText('Out of memory')).toBeNull();
      expect(names).toEqual(next === 'Download' ? ['Untitled.chiyogami.json'] : []);
    },
  );

  it('REQ-024 tells why the PNG preview could not be drawn, on the screen that shows it', async () => {
    await workspace();
    manage();
    vi.spyOn(core.WasmEditor.prototype, 'frameRgba').mockImplementationOnce(() => {
      throw new Error('No picture');
    });
    importPng('sprite.png');
    await screen.findByRole('button', { name: 'Add to this project' });
    expect(openDialog().getByRole('alert').textContent).toBe('No picture');
    fireEvent.click(openDialog().getByRole('button', { name: 'Open as new project…' }));
    await screen.findByRole('button', { name: 'Replace' });
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('REQ-032 keeps telling why the image to delete could not be drawn after the project is saved there', async () => {
    downloads();
    await openTown();
    await saved();
    vi.spyOn(core.WasmEditor.prototype, 'frameRgba').mockImplementationOnce(() => {
      throw new Error('No picture');
    });
    await askToDelete('Tree');
    expect(openDialog().getByRole('alert').textContent).toBe('No picture');
    fireEvent.click(openDialog().getByRole('button', { name: 'Download' }));
    expect(openDialog().getByRole('alert').textContent).toBe('No picture');
  });

  it('drops the message of one page when the other opens', async () => {
    const { canvas } = await workspace();
    fireEvent.click(button('Locked — Layer 1'));
    dot(canvas, 0);
    expect(screen.getByRole('alert').textContent).toMatch(/locked/);
    manage();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('closes an open Add Image dialog when browser navigation leaves the management page', async () => {
    await workspace();
    manage();
    chooseMenuItem('Add Image…');
    expect(screen.getByRole('dialog', { name: 'Add image' })).toBeDefined();
    act(() => history.back());
    await screen.findByLabelText('Canvas');
    expect(screen.queryByRole('dialog')).toBeNull();
    manage();
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});

function drawer() {
  return screen.getByRole('navigation', { name: 'Assets' });
}

function shownDrawer() {
  return screen.queryByRole('navigation', { name: 'Assets' });
}

function drawerEntries() {
  return within(drawer())
    .getAllByRole('link', { name: / px/ })
    .map((link) => [link.textContent, link.getAttribute('aria-current')]);
}

function drawerPictures() {
  return [...drawer().querySelectorAll('canvas')];
}

function panelToggles() {
  return screen
    .getAllByRole('button', { name: /^(Hide|Show) / })
    .map((toggle) => `${toggle.getAttribute('aria-label')}: ${toggle.getAttribute('aria-expanded')}`);
}

describe('REQ-033 folding the panels', () => {
  it('folds each panel on its own, on the pages of images and maps alike, until the page is loaded again', async () => {
    await openVillage();
    expect(panelToggles()).toEqual(['Hide side panel: true', 'Hide tiles: true']);
    fireEvent.click(button('Hide side panel'));
    expect(panelToggles()).toEqual(['Show side panel: false', 'Hide tiles: true']);
    manage();
    fireEvent.click(await screen.findByRole('link', { name: /^Hero/ }));
    await screen.findByLabelText('Canvas');
    expect(panelToggles()).toEqual(['Show side panel: false', 'Hide frames: true']);
    fireEvent.click(button('Hide frames'));
    fireEvent.click(button('Show side panel'));
    manage();
    fireEvent.click(await screen.findByRole('link', { name: /^Village/ }));
    await screen.findByLabelText('Canvas');
    expect(panelToggles()).toEqual(['Hide side panel: true', 'Show tiles: false']);
    await saved();
    cleanup();
    render(<Page />);
    await screen.findByLabelText('Canvas');
    expect(panelToggles()).toEqual(['Hide side panel: true', 'Hide tiles: true']);
  });

  it('keeps the floating pixels, the chosen things and the history, and waits while the pointer draws', async () => {
    const { canvas } = await workspace();
    fireEvent.click(button('Color 3'));
    fireEvent.click(screen.getByRole('tab', { name: 'Console check' }));
    dot(canvas, 0);
    fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
    fireEvent.click(button('Flip horizontal'));
    for (const name of ['Hide side panel', 'Hide frames', 'Show side panel', 'Show frames'])
      fireEvent.click(button(name));
    expect(screen.getByText('Enter to apply · Esc to cancel')).toBeDefined();
    expect(currentColor()).toMatch(/^3/);
    expect(screen.getByRole('tab', { selected: true }).textContent).toBe('Console check');
    pressKey('Escape');
    fireEvent.click(button('Undo'));
    expect(button('Undo').matches(':disabled')).toBe(true);
    fireEvent.click(button('Pencil'));
    fireEvent.pointerDown(canvas, { button: 0, pointerId: 1, clientX: 15, clientY: 25 });
    expect(['Hide side panel', 'Hide frames'].map((name) => button(name).matches(':disabled'))).toEqual([true, true]);
  });

  it('REQ-017 plays on and steps through the frames while they are folded', async () => {
    const { pass } = await openPlayable(3);
    fireEvent.click(button('Play'));
    pass(0);
    fireEvent.click(button('Hide frames'));
    pass(100);
    expect(played()).toBe('Playing 2 / 3');
    fireEvent.click(button('Stop'));
    fireEvent.click(button('Next frame'));
    expect(screen.getByRole('region', { name: 'Frames' }).textContent).toContain('2 of 3');
  });

  it('REQ-017 reveals the selected frame when the side panel folds or opens', async () => {
    await openPlayable(3);
    const chosenFrame = screen.getByLabelText('Frame 3');
    const frameList = chosenFrame.parentElement;
    if (!frameList) throw new Error('Missing frame list');
    fireEvent.click(chosenFrame);
    vi.spyOn(frameList, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 120, 80));
    vi.spyOn(chosenFrame, 'getBoundingClientRect').mockReturnValue(new DOMRect(150, 0, 60, 60));
    for (const toggle of ['Hide side panel', 'Show side panel']) {
      frameList.scrollLeft = 40;
      fireEvent.click(button(toggle));
      expect(frameList.scrollLeft).toBe(130);
    }
  });

  it('REQ-020 reveals the selected tile when the side panel folds or opens', async () => {
    await openVillage();
    const sheet = document.querySelector<HTMLElement>('.tile-sheet');
    if (!sheet) throw new Error('Missing tile sheet');
    vi.spyOn(sheet, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 120, 80));
    const measure = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      return this.tagName === 'SPAN' && this.closest('.tile-sheet') === sheet
        ? new DOMRect(160, 0, 32, 32)
        : measure.call(this);
    });
    for (const toggle of ['Hide side panel', 'Show side panel']) {
      sheet.scrollLeft = 20;
      fireEvent.click(button(toggle));
      expect(sheet.scrollLeft).toBe(92);
    }
  });
});

describe('REQ-033 the list of images on the page of one', () => {
  it('shows the project and its images as they are drawn now, and leads to another one', async () => {
    const { painted } = await openTown();
    expect(screen.queryByRole('button', { name: 'Assets' })).toBeNull();
    fireEvent.click(card('Hero').getByRole('link'));
    const canvas = await shownCanvas(2);
    expect(shownDrawer()).toBeNull();
    click(canvas, 1, 0);
    fireEvent.click(button('Add frame'));
    openDrawer();
    expect(within(drawer()).getByRole('heading').textContent).toBe('Town');
    expect(within(drawer()).getByText('2 images')).toBeDefined();
    expect(drawerEntries()).toEqual([
      ['Hero2 × 1 px · 2 frames', 'page'],
      ['Tree3 × 2 px · 2 frames', null],
    ]);
    expect(drawerPictures().map(({ dataset }) => dataset.picture)).toEqual([HERO, TREE]);
    const [hero] = drawerPictures();
    expect(painted(hero)).toEqual([0, 1]);
    fireEvent.click(within(drawer()).getByRole('link', { name: /^Tree/ }));
    expect([location.pathname, shownDrawer()]).toEqual([`/images/${TREE}`, null]);
    await shownCanvas(3);
    expect(button('Undo')).toHaveProperty('disabled', true);
  });

  it('lists the maps after the images in the same list', async () => {
    const { painted } = await openTown(TOWN_WITH_MAP);
    visit(TREE);
    await shownCanvas(3);
    openDrawer();
    expect(within(drawer()).getByText('2 images · 1 map')).toBeDefined();
    expect(headings()).toEqual(['Images', 'Maps']);
    const map = within(drawer()).getByRole('link', { name: /^Village/ });
    expect([map.textContent, map.getAttribute('href')]).toEqual([
      'Village3 × 2 tiles · 3 × 2 px',
      `/maps/${VILLAGE.id}`,
    ]);
    expect(drawerPictures().map(({ dataset }) => dataset.picture)).toEqual([HERO, TREE, VILLAGE.id]);
    expect(painted(drawerPictures()[2])).toEqual([5]);
  });

  it('leads to the images by the name of the project and from the list', async () => {
    await openTree();
    expect([projectLink().textContent, projectLink().title]).toEqual(['Town', 'Town']);
    fireEvent.click(projectLink());
    expect([location.pathname, cardNames()]).toEqual(['/', ['Hero', 'Tree']]);
    visit(TREE);
    await shownCanvas(3);
    openDrawer();
    fireEvent.click(within(drawer()).getByRole('link', { name: 'Manage assets' }));
    expect([location.pathname, cardNames()]).toEqual(['/', ['Hero', 'Tree']]);
  });

  it('gives the focus back to its button when it closes with the focus inside', async () => {
    await openTree();
    openDrawer();
    within(drawer()).getByRole('link', { name: /^Hero/ }).focus();
    drawer().hidePopover();
    expect(document.activeElement).toBe(button('Assets'));
  });

  it('leaves the images page usable when the name of the project is followed from under the open list', async () => {
    await openTree();
    openDrawer();
    fireEvent.click(projectLink());
    expect([cardNames(), screen.getByRole('main').closest('[inert]')]).toEqual([['Hero', 'Tree'], null]);
  });

  it('settles a floating selection and clears the history when it leads to another image', async () => {
    const { create } = downloads();
    const { canvas } = await openTree();
    fireEvent.click(button('Select'));
    click(canvas, 1, 0);
    fireEvent.pointerDown(canvas, at(1, 0));
    fireEvent.pointerMove(canvas, at(2, 1));
    openDrawer();
    fireEvent.click(within(drawer()).getByRole('link', { name: /^Hero/ }));
    await shownCanvas(2);
    expect(button('Undo')).toHaveProperty('disabled', true);
    manage();
    const [hero, tree] = await savedImages(create);
    expect([hero, tree.frames[0].cels[0].pixels]).toEqual([TOWN[0], '000000000002']);
  });

  it.each([
    ['Escape or a click outside', () => drawer().hidePopover()],
    ['its button', () => fireEvent.click(button('Assets'))],
    ['the image shown', () => fireEvent.click(within(drawer()).getByText('Tree'))],
  ])('closes by %s without leaving the image', async (_way, close) => {
    const { canvas } = await openTree();
    click(canvas, 0, 0);
    openDrawer();
    expect([canvas.closest('[inert]'), projectLink().closest('[inert]')]).toEqual([screen.getByRole('main'), null]);
    fireEvent.click(within(drawer()).getByRole('heading'));
    fireEvent.keyDown(document, { key: 'e', shiftKey: true });
    expect(button('Eraser').getAttribute('aria-pressed')).toBe('false');
    close();
    expect([shownDrawer(), location.pathname]).toEqual([null, `/images/${TREE}`]);
    expect(canvas.closest('[inert]')).toBeNull();
    expect(button('Undo')).toHaveProperty('disabled', false);
    fireEvent.keyDown(document, { key: 'e', shiftKey: true });
    expect(button('Eraser').getAttribute('aria-pressed')).toBe('true');
  });

  it('holds the pictures only of the images in view, and none once closed', async () => {
    const { painted, scroll, observers } = await openTown();
    visit(HERO);
    await shownCanvas(2);
    const observersBefore = observers.size;
    openDrawer();
    const [, tree] = drawerPictures();
    scroll(tree, false);
    expect(painted(tree)).toBe('blank');
    fireEvent.click(button('Assets'));
    expect(observers.size).toBe(observersBefore);
  });
});

async function leavesTheEditor() {
  await vi.waitFor(() => expect(screen.queryByLabelText('Canvas')).toBeNull());
}

describe('REQ-033 leaving the image', () => {
  const point = { pointerId: 1, button: 0, clientX: 35, clientY: 25 };
  const blank = '00'.repeat(27);
  const ways = {
    'the link': manage,
    'the browser back': () => act(() => history.back()),
  };

  it.each(
    Object.entries(ways).flatMap(([way, leave]) => [
      { state: 'nothing unfinished', way, leave, start: () => {}, row: '0101000000', raised: 0 },
      {
        state: 'a stroke being drawn',
        way,
        leave,
        start: (canvas: HTMLElement) => fireEvent.pointerDown(canvas, point),
        row: '0101000000',
        raised: 0,
      },
      {
        state: 'a floating selection',
        way,
        leave,
        start: () => {
          fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
          fireEvent.click(button('Flip horizontal'));
          fireEvent.click(button('Flip horizontal'));
          for (let step = 0; step < 3; step++) fireEvent.keyDown(document, { key: 'ArrowRight' });
        },
        row: '0000000101',
        raised: 1,
      },
      {
        state: 'a floating selection held by the pointer',
        way,
        leave,
        start: (canvas: HTMLElement) => {
          fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
          fireEvent.pointerDown(canvas, point);
          fireEvent.pointerMove(canvas, { ...point, clientX: 65 });
        },
        row: '0000000101',
        raised: 1,
      },
    ]),
  )('settles $state by $way, saves it and forgets the history', async ({ start, leave, row, raised }) => {
    await seedDefaultProject();
    const { create } = downloads();
    const { call, everything } = agent();
    const leaveImage = vi.spyOn(core.WasmEditor.prototype, 'leave');
    canvasApi();
    const app = render(
      <StrictMode>
        <Page />
      </StrictMode>,
    );
    const canvas = await openImage();
    acceptPointers(canvas);
    dot(canvas, 0);
    dot(canvas, 1);
    await saved();
    const revision = Number(revisionOf(call('get_project')).split('-')[1]);
    start(canvas);
    expect(leaveImage).not.toHaveBeenCalled();
    leave();
    await leavesTheEditor();
    expect(leaveImage).toHaveBeenCalledOnce();
    expect(everything()[1].answer.rows).toContain(row + blank);
    expect(call('get_project').answer).toMatchObject({
      revision: expect.stringMatching(new RegExp(`-${revision + raised}$`)),
      can_undo: false,
      can_redo: false,
    });
    chooseMenuItem('Download');
    expect(screen.queryByRole('alert')).toBeNull();
    const file = JSON.parse((await create.mock.lastCall?.[0].text()) ?? '');
    expect(file.images[0].frames[0].cels[0].pixels.slice(0, 64)).toBe(row + blank);
    await saved();
    await openImage();
    expect([button('Undo'), button('Redo')].map((entry) => entry.matches(':disabled'))).toEqual([true, true]);
    app.unmount();
    render(<Page />);
    await screen.findByLabelText('Canvas');
    expect(everything()[1].answer.rows).toContain(row + blank);
  });

  it.each(Object.entries(ways))('stops playback by %s and starts again on the first frame', async (_way, leave) => {
    const { call } = agent();
    const { pass, waiting } = await openPlayable(2);
    fireEvent.click(button('Frame 2'));
    const { revision } = call('get_project').answer;
    fireEvent.click(button('Play'));
    pass(0);
    expect(waiting.size).toBe(1);
    leave();
    await leavesTheEditor();
    expect([waiting.size, call('get_project').answer.revision]).toEqual([0, revision]);
    await openImage();
    expect([played(), selectedFrame()]).toEqual([undefined, '1']);
  });
});

async function openTown(json = TOWN_PROJECT) {
  const thumbnails = thumbnailObservers();
  await workspace();
  manage();
  const painted = recordPictures();
  await openProject(json);
  return { ...thumbnails, painted };
}

async function openTree() {
  const { painted } = await openTown();
  visit(TREE);
  return { painted, canvas: await shownCanvas(3) };
}

function visit(image: string) {
  history.pushState(null, '', `/images/${image}`);
  fireEvent.popState(window);
}

async function shownCanvas(width: number) {
  const canvas = await screen.findByLabelText<HTMLCanvasElement>('Canvas');
  await vi.waitFor(() => expect(canvas.width).toBe(width));
  acceptPointers(canvas);
  return canvas;
}

function at(x: number, y: number, { width, height } = { width: 3, height: 2 }) {
  return {
    pointerId: 1,
    button: 0,
    clientX: 10 + ((x + 0.5) * 320) / width,
    clientY: 20 + ((y + 0.5) * 320) / height,
  };
}

function click(canvas: HTMLElement, x: number, y: number) {
  fireEvent.pointerDown(canvas, at(x, y));
  fireEvent.pointerUp(canvas, at(x, y));
}

async function savedImages(create: ReturnType<typeof downloads>['create']) {
  chooseMenuItem('Download');
  return JSON.parse((await create.mock.lastCall?.[0].text()) ?? '').images;
}

function cardNode(name: string) {
  const found = screen.getByText(name, { selector: '.cards a > strong' }).closest('li');
  if (!found) throw new Error(`No card for ${name}`);
  return found;
}

function card(name: string) {
  return within(cardNode(name));
}

function pictureOn(name: string) {
  const found = card(name).getByRole('link').querySelector('canvas');
  if (!found) throw new Error(`No picture of ${name}`);
  return found;
}

function cardNames() {
  return cards().map(([text]) => text?.replace(/\d+ × .*/, ''));
}

function headings() {
  return screen.queryAllByRole('heading', { level: 3 }).map(({ textContent }) => textContent);
}

async function savedMaps(create: ReturnType<typeof downloads>['create']) {
  chooseMenuItem('Download');
  return JSON.parse((await create.mock.lastCall?.[0].text()) ?? '').maps;
}

function openTiles() {
  chooseMenuItem('Tiles…', cardNode('Tree'));
}

function openDialogText() {
  return screen.getByRole('dialog').textContent;
}

async function askToDelete(name: string) {
  chooseMenuItem('Delete…', cardNode(name));
  await screen.findByRole('dialog');
}

function openDialog() {
  return within(screen.getByRole('dialog'));
}

describe('REQ-032 and REQ-033 managing the images', () => {
  it('lists every image in order with its picture, name, size and number of frames, each leading to its page', async () => {
    const { painted } = await openTown();
    expect(screen.getByText('2 images')).toBeDefined();
    expect(cards()).toEqual([
      ['Hero2 × 1 px · 1 frame', `/images/${HERO}`],
      ['Tree3 × 2 px · 2 frames', `/images/${TREE}`],
    ]);
    expect(['Hero', 'Tree'].map((name) => painted(pictureOn(name)))).toEqual([[0], [1]]);
    expect(['Hero', 'Tree'].map((name) => pictureOn(name).style.width)).toEqual(['168px', '168px']);
    expect(card('Tree').getByText('Tree').title).toBe('Tree');
    fireEvent.click(card('Tree').getByRole('link'));
    expect(location.pathname).toBe(`/images/${TREE}`);
    expect(screen.getByRole('banner').textContent).toMatch(/^☰Town\/Tree3 × 2 px/);
    expect(document.title).toBe('Tree – Town – chiyogami');
  });

  it('holds the pictures only of the cards in view', async () => {
    const { painted, scroll, observers } = await openTown();
    const pictures = () => ['Hero', 'Tree'].map((name) => painted(pictureOn(name)));
    scroll(pictureOn('Hero'), false);
    expect(pictures()).toEqual(['blank', [1]]);
    scroll(pictureOn('Hero'), true);
    expect(pictures()).toEqual([[0], [1]]);
    visit(HERO);
    expect(observers.size).toBe(0);
    await shownCanvas(2);
  });

  it('adds an image with the colors of the first one, opens it, and saves it', async () => {
    const { create } = downloads();
    await openTown();
    await saved();
    chooseMenuItem('Add Image…');
    const field = (label: string) => openDialog().getByLabelText<HTMLInputElement>(label).value;
    expect(['Name', 'Width', 'Height', 'Palette (RRGGBBAA)'].map(field)).toEqual([
      'Image 3',
      '32',
      '32',
      '00000000 112233ff',
    ]);
    expect(openDialog().getByText(/^Starts with the colors of Hero, the first image/)).toBeDefined();
    fillField('Name', 'House');
    fillField('Width', '4');
    fireEvent.click(openDialog().getByRole('button', { name: 'Add image' }));
    expect(await screen.findByLabelText('Canvas')).toMatchObject({ width: 4, height: 32 });
    expect(document.title).toBe('House – Town – chiyogami');
    await saved();
    manage();
    expect([cardNames(), screen.getByText('3 images').tagName]).toEqual([['Hero', 'Tree', 'House'], 'SPAN']);
    const images = await savedImages(create);
    expect(images.slice(0, 2)).toEqual(TOWN);
    expect(images[2]).toMatchObject({ name: 'House', palette: TOWN[0].palette });
  });

  it('renames an image alone and saves it', async () => {
    const { create } = downloads();
    await openTown();
    await saved();
    chooseMenuItem('Rename…', cardNode('Tree'));
    expect(openDialog().getByLabelText('Name')).toHaveProperty('value', 'Tree');
    fillField('Name', 'Oak');
    await confirm('Rename');
    expect([cardNames(), warnsOnClose()]).toEqual([['Hero', 'Oak'], false]);
    expect(await savedImages(create)).toEqual([TOWN[0], { ...TOWN[1], name: 'Oak' }]);
  });

  it.each([
    ['Add Image…', 'Add image', () => chooseMenuItem('Add Image…')],
    ['Rename…', 'Rename', () => chooseMenuItem('Rename…', cardNode('Tree'))],
  ])(
    'keeps the %s dialog open with the reason of the core, and changes nothing when cancelled',
    async (_opener, action, open) => {
      const { call } = agent();
      await openTown();
      const before = call('get_project').answer;
      open();
      fillField('Name', ' ');
      fireEvent.click(openDialog().getByRole('button', { name: action }));
      expect((await openDialog().findByRole('alert')).textContent).toBe('an image name needs non-whitespace text');
      fireEvent.click(openDialog().getByRole('button', { name: 'Cancel' }));
      expect([screen.queryByRole('dialog'), screen.queryByRole('alert')]).toEqual([null, null]);
      expect(call('get_project').answer).toEqual(before);
    },
  );

  it('confirms a deletion on Cancel, lets the project be saved first, and stays with the images', async () => {
    const { create } = downloads();
    const { painted } = await openTown();
    await saved();
    visit(TREE);
    await shownCanvas(3);
    act(() => history.back());
    await leavesTheEditor();
    await askToDelete('Tree');
    const dialog = openDialog();
    expect(dialog.getByRole('heading').textContent).toBe('Delete image?');
    expect(painted(dialog.getByLabelText<HTMLCanvasElement>('Image preview'))).toEqual([1]);
    expect(screen.getByRole('dialog').textContent).toContain('Tree · 3 × 2 px · 2 frames');
    expect(screen.getByRole('dialog').textContent).toContain(
      'Its layers, frames, ranges and palette go with it. Deleting an image can’t be undone. Download saves the project as it is now, with this image.',
    );
    expect(dialogButtons()).toEqual(['Download', 'Cancel', 'Delete (danger)']);
    expect(document.activeElement).toBe(dialog.getByRole('button', { name: 'Cancel' }));
    fireEvent.click(dialog.getByRole('button', { name: 'Download' }));
    expect(JSON.parse((await create.mock.lastCall?.[0].text()) ?? '').images).toEqual(TOWN);
    fireEvent.click(dialog.getByRole('button', { name: 'Cancel' }));
    expect([screen.queryByRole('dialog'), cardNames(), warnsOnClose()]).toEqual([null, ['Hero', 'Tree'], false]);

    await askToDelete('Tree');
    await confirm('Delete');
    expect([screen.queryByRole('dialog'), cardNames(), location.pathname]).toEqual([null, ['Hero'], '/']);
    expect(screen.getByText('1 image').tagName).toBe('SPAN');
    await saved();
    act(() => history.forward());
    await vi.waitFor(() =>
      expect(screen.queryByRole('alert')?.textContent).toBe('This project has no image at that address.'),
    );
    expect(location.pathname).toBe('/');
    cleanup();
    render(<Page />);
    await screen.findByText('1 image');
    expect(cardNames()).toEqual(['Hero']);
  });

  it.each([
    ['Hero', 'Tree'],
    ['Tree', 'Hero'],
  ])('moves the focus to a neighbor after deleting %s', async (deleted, neighbor) => {
    await openTown();
    const opener = card(deleted).getByRole('button', { name: `${deleted} menu` });
    opener.focus();
    await askToDelete(deleted);
    await confirm('Delete');
    expect(cardNames()).toEqual([neighbor]);
    expect(document.activeElement).toBe(card(neighbor).getByRole('link'));
  });

  it('REQ-024 adds a PNG after the images of this project, stays with them, and saves it', async () => {
    const { create } = downloads();
    const read = vi.spyOn(core.WasmEditor, 'importPng');
    await openTown();
    await saved();
    importPng('village.png');
    await screen.findByLabelText('PNG preview');
    expect(openDialog().getByRole('heading').textContent).toBe('Import PNG');
    expect(screen.getByRole('dialog').textContent).toContain('village · 1 × 1 px · 2 colors');
    expect(
      openDialog()
        .getAllByRole('button')
        .map(({ textContent }) => textContent),
    ).toEqual(['Open as new project…', 'Cancel', 'Add to this project']);
    expect(document.activeElement).toBe(button('Add to this project'));
    expect([cardNames(), warnsOnClose()]).toEqual([['Hero', 'Tree'], false]);
    await confirm('Add to this project');
    expect([screen.queryByRole('dialog'), location.pathname]).toEqual([null, '/']);
    expect([cardNames(), screen.getByText('3 images').tagName]).toEqual([['Hero', 'Tree', 'village'], 'SPAN']);
    expect(document.activeElement).toBe(button('Asset'));
    expect([warnsOnClose(), read.mock.calls.length]).toEqual([false, 1]);
    const images = await savedImages(create);
    expect([images.slice(0, 2), images[2].name]).toEqual([TOWN, 'village']);
    cleanup();
    render(<Page />);
    await screen.findByText('3 images');
    expect(cardNames()).toEqual(['Hero', 'Tree', 'village']);
  });

  it.each(['added', 'refused'])('REQ-024 leaves the page while a PNG is %s, and loses no memory', async (how) => {
    const read = vi.spyOn(core.WasmEditor, 'importPng');
    await openTown();
    await saved();
    const free = vi.spyOn(core.WasmEditor.prototype, 'free');
    importPng('village.png');
    await screen.findByRole('button', { name: 'Add to this project' });
    const { addFirstImageOf } = core.WasmEditor.prototype;
    let png: core.WasmEditor | undefined;
    vi.spyOn(core.WasmEditor.prototype, 'addFirstImageOf').mockImplementation(function (this: core.WasmEditor, other) {
      png = other;
      if (how === 'refused') throw new Error('No room');
      addFirstImageOf.call(this, other);
    });
    fireEvent.click(button('Add to this project'));
    fireEvent.click(card('Hero').getByRole('link'));
    await shownCanvas(2);
    expect(free.mock.contexts.filter((freed) => freed === png)).toHaveLength(1);
    if (how === 'refused') await screen.findByText('No room');
    manage();
    await screen.findByText(how === 'added' ? '3 images' : '2 images');
    expect(cardNames()).toEqual(how === 'added' ? ['Hero', 'Tree', 'village'] : ['Hero', 'Tree']);
    expect(read).toHaveBeenCalledOnce();
  });

  it('REQ-024 tells why a PNG cannot be added, keeps the project, and can still open that PNG as a new one', async () => {
    const { everything } = agent();
    await core.loadCore();
    const full = core.WasmEditor.openJson(new TextEncoder().encode(TOWN_PROJECT));
    while (full.images().length < 64) full.addImage('More', 1, 1, new Uint8Array(4));
    const json = new TextDecoder().decode(full.json());
    full.free();
    const read = vi.spyOn(core.WasmEditor, 'importPng');
    await openTown(json);
    await saved();
    const before = everything();
    importPng('village.png');
    fireEvent.click(await screen.findByRole('button', { name: 'Add to this project' }));
    expect((await openDialog().findByRole('alert')).textContent).toBe(
      'a project holds at most 64 images; delete one first',
    );
    expect(openDialog().getByLabelText('PNG preview')).toBeDefined();
    expect([everything(), warnsOnClose()]).toEqual([before, false]);
    fireEvent.click(button('Open as new project…'));
    await screen.findByRole('button', { name: 'Replace' });
    expect(openDialog().queryByRole('alert')).toBeNull();
    await confirm('Replace');
    expect([cardNames(), read.mock.calls.length]).toEqual([['village'], 1]);
  });

  it.each([
    ['.png', undefined],
    [' .png', 'a name needs non-whitespace text'],
    ['x'.repeat(301) + '.png', 'the name is too long (at most 300 UTF-8 bytes)'],
  ])('REQ-024 names the image after the file "%s" by the rules of the core', async (file, refusal) => {
    await workspace();
    manage();
    importPng(file);
    if (refusal) {
      expect((await screen.findByRole('alert')).textContent).toBe(refusal);
      expect([screen.queryByRole('dialog'), cards().length]).toEqual([null, 1]);
      return;
    }
    await screen.findByRole('button', { name: 'Add to this project' });
    await confirm('Add to this project');
    expect(card('Untitled').getByRole('link').textContent).toBe('Untitled1 × 1 px · 1 frame');
    expect(cards()).toHaveLength(2);
  });

  it('REQ-019 keeps an image that a map uses, and names the map and its layer', async () => {
    await openTown(TOWN_WITH_MAP);
    chooseMenuItem('Delete…', cardNode('Tree'));
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Tree is used on map Village: 2 cells of layer Ground (first at 1, 0). Erase them or delete the map first',
    );
    expect([screen.queryByRole('dialog'), cardNames()]).toEqual([null, ['Hero', 'Tree']]);
  });

  it('dismisses why an action was refused, and tells it again when the action is refused again', async () => {
    await openTown(TOWN_WITH_MAP);
    for (let attempt = 0; attempt < 2; attempt += 1) {
      chooseMenuItem('Delete…', cardNode('Tree'));
      const reason = (await screen.findByRole('alert')).textContent;
      expect(reason).toContain('Tree is used on map Village');
      fireEvent.click(dismissal(reason));
      expect(screen.queryByRole('alert')).toBeNull();
    }
  });

  it('REQ-033 looks the same without maps, with each card menu offering Rename, Tiles and Delete', async () => {
    await openTown();
    expect(headings()).toEqual([]);
    const trigger = card('Tree').getByRole('button', { name: 'Tree menu' });
    expect(trigger.getAttribute('aria-haspopup')).toBe('menu');
    expect(
      [...cardNode('Tree').querySelectorAll('[role="menu"] [role="group"]')].map((group) =>
        menuItems(group).map(({ textContent }) => textContent),
      ),
    ).toEqual([['Rename…', 'Tiles…'], ['Delete…']]);
    expect(menuItem('Add Map…')).toBeDefined();

    chooseMenuItem('Rename…', cardNode('Tree'));
    fireEvent.click(openDialog().getByRole('button', { name: 'Cancel' }));
    expect(document.activeElement).toBe(trigger);

    chooseMenuItem('Tiles…', cardNode('Tree'));
    fireEvent(screen.getByRole('dialog'), new Event('cancel', { cancelable: true }));
    expect(document.activeElement).toBe(trigger);

    chooseMenuItem('Rename…', cardNode('Tree'));
    fillField('Name', 'Pine');
    await confirm('Rename');
    expect(document.activeElement).toBe(card('Pine').getByRole('button', { name: 'Pine menu' }));

    chooseMenuItem('Tiles…', cardNode('Pine'));
    await confirm('Save tiles');
    expect(document.activeElement).toBe(card('Pine').getByRole('button', { name: 'Pine menu' }));
  });

  it('REQ-033 disambiguates card menu labels when assets share a name', async () => {
    const duplicate = structuredClone(JSON.parse(TOWN_WITH_MAP));
    duplicate.images[0].name = 'Same';
    duplicate.images[1].name = 'Same';
    duplicate.maps[0].name = 'Same';
    await openTown(JSON.stringify(duplicate));
    expect(screen.getByRole('button', { name: 'Same (image 1) menu' })).toBeDefined();
    expect(screen.getByRole('button', { name: 'Same (image 2) menu' })).toBeDefined();
    expect(screen.getByRole('button', { name: 'Same (map) menu' })).toBeDefined();
  });

  it('REQ-020 and REQ-033 list the maps after the images, each with its picture and size and leading to its page', async () => {
    const { painted } = await openTown(TOWN_WITH_MAP);
    expect(screen.getByText('2 images · 1 map').tagName).toBe('SPAN');
    expect([headings(), cardNames()]).toEqual([
      ['Images', 'Maps'],
      ['Hero', 'Tree'],
    ]);
    const link = card('Village').getByRole('link');
    expect([link.textContent, link.getAttribute('href')]).toEqual([
      'Village3 × 2 tiles · 3 × 2 px',
      `/maps/${VILLAGE.id}`,
    ]);
    expect(painted(pictureOn('Village'))).toEqual([5]);
    expect(card('Village').getByRole('button', { name: 'Village menu' }).getAttribute('aria-haspopup')).toBe('menu');
    expect(
      [...cardNode('Village').querySelectorAll('[role="menu"] [role="group"]')].map((group) =>
        menuItems(group).map(({ textContent }) => textContent),
      ),
    ).toEqual([['Rename…'], ['Delete…']]);
  });

  it('REQ-020 keeps the Maps heading when the last image is deleted while a map remains', async () => {
    const emptyMap = structuredClone(JSON.parse(TOWN_WITH_MAP));
    emptyMap.images = [emptyMap.images[0]];
    emptyMap.maps[0].cells[0].rows = [
      [0, 0, 0],
      [0, 0, 0],
    ];
    await openTown(JSON.stringify(emptyMap));
    expect(headings()).toEqual(['Images', 'Maps']);
    await askToDelete('Hero');
    await confirm('Delete');
    expect(headings()).toEqual(['Maps']);
    expect(screen.getByText('1 map').tagName).toBe('SPAN');
    expect(document.activeElement).toBe(card('Village').getByRole('link'));
  });

  it('REQ-020 renames a map alone, saves it, and deletes it after asking', async () => {
    const { create } = downloads();
    const { painted } = await openTown(TOWN_WITH_MAP);
    await saved();
    chooseMenuItem('Rename…', cardNode('Village'));
    expect(openDialog().getByRole('heading').textContent).toBe('Rename map');
    fillField('Name', 'City');
    await confirm('Rename');
    expect([await savedMaps(create), warnsOnClose()]).toEqual([[{ ...VILLAGE, name: 'City' }], false]);

    await askToDelete('City');
    expect(openDialog().getByRole('heading').textContent).toBe('Delete map?');
    expect(dialogButtons()).toEqual(['Download', 'Cancel', 'Delete (danger)']);
    expect(document.activeElement).toBe(openDialog().getByRole('button', { name: 'Cancel' }));
    expect(painted(openDialog().getByLabelText<HTMLCanvasElement>('Map preview'))).toEqual([5]);
    expect(screen.getByRole('dialog').textContent).toContain('City · 3 × 2 tiles · 3 × 2 px');
    expect(screen.getByRole('dialog').textContent).toContain(
      'Its layers go with it. Deleting a map can’t be undone. Download saves the project as it is now, with this map.',
    );
    await confirm('Delete');
    expect(document.activeElement).toBe(card('Tree').getByRole('link'));
    expect([await savedMaps(create), headings()]).toEqual([[], []]);
    await saved();
    cleanup();
    render(<Page />);
    await screen.findByText('2 images');
  });

  it('REQ-020 tells why a map with a locked layer cannot be deleted without asking to confirm', async () => {
    const locked = structuredClone(JSON.parse(TOWN_WITH_MAP));
    locked.maps[0].layers[0].locked = true;
    await openTown(JSON.stringify(locked));
    chooseMenuItem('Delete…', cardNode('Village'));
    expect((await screen.findByRole('alert')).textContent).toBe(
      'a map cannot be deleted while a layer is locked ("Ground"); unlock it first',
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('REQ-019 cuts an image into tiles of a size shown before saving, and makes it no tiles again', async () => {
    const { create } = downloads();
    const { painted } = await openTown();
    await saved();
    const use = () => openDialog().getByLabelText<HTMLInputElement>('Use this image as tiles');
    const size = () => ['Tile width', 'Tile height'].map((name) => openDialog().getByLabelText<HTMLInputElement>(name));
    openTiles();
    expect(openDialog().getByRole('heading').textContent).toBe('Tiles of Tree');
    expect([use().checked, ...size().map(({ disabled }) => disabled), openDialogText()?.includes('maps')]).toEqual([
      false,
      true,
      true,
      false,
    ]);
    expect(painted(openDialog().getByLabelText<HTMLCanvasElement>('Tiles preview'))).toEqual([1]);
    fireEvent.click(use());
    expect(size().map(({ value }) => value)).toEqual(['16', '16']);
    expect(openDialog().getByRole('alert').textContent).toBe(
      'a tile of this image is at least 1 × 1 and at most 3 × 2 pixels',
    );
    expect(openDialog().getByRole('button', { name: 'Save tiles' })).toHaveProperty('disabled', true);
    fillField('Tile width', '1');
    fillField('Tile height', '2');
    expect(openDialog().getByText('3 columns × 1 row · 3 tiles')).toBeDefined();
    expect(openDialogText()).not.toContain('left over');
    fillField('Tile width', '2');
    fillField('Tile height', '1');
    expect([openDialog().getByText('1 column × 2 rows · 2 tiles').tagName, openDialog().queryByRole('alert')]).toEqual([
      'STRONG',
      null,
    ]);
    expect(openDialogText()).toContain('Pixels left over at the right and bottom are not used.');
    expect(openDialogText()).toContain('These tiles can be placed on maps made of 2 × 1 px tiles.');
    await confirm('Save tiles');
    expect(warnsOnClose()).toBe(false);
    expect(await savedImages(create)).toEqual([TOWN[0], { ...TOWN[1], tiles: { first: 1, width: 2, height: 1 } }]);

    openTiles();
    expect([use().checked, ...size().map(({ value }) => value)]).toEqual([true, '2', '1']);
    fireEvent.click(use());
    await confirm('Save tiles');
    expect(await savedImages(create)).toEqual(TOWN);
  });

  it('REQ-019 says that pixels are left over when only the height does not fit', async () => {
    const town = JSON.parse(TOWN_PROJECT);
    town.images[1].height = 3;
    for (const { cels } of town.images[1].frames) for (const cel of cels) cel.pixels = '00'.repeat(9);
    await openTown(JSON.stringify(town));
    openTiles();
    fireEvent.click(openDialog().getByLabelText('Use this image as tiles'));
    fillField('Tile width', '1');
    fillField('Tile height', '2');
    expect(openDialog().getByText('3 columns × 1 row · 3 tiles')).toBeDefined();
    expect(openDialogText()).toContain('Pixels left over at the right and bottom are not used.');
  });

  it('REQ-019 keeps the size of tiles on a map, and says in the dialog where they are', async () => {
    const { create } = downloads();
    await openTown(TOWN_WITH_MAP);
    openTiles();
    fillField('Tile width', '3');
    fireEvent.click(openDialog().getByRole('button', { name: 'Save tiles' }));
    expect((await openDialog().findByRole('alert')).textContent).toBe(
      'Tree is used on map Village: 2 cells of layer Ground (first at 1, 0). Erase them or delete the map first',
    );
    fireEvent.click(openDialog().getByRole('button', { name: 'Cancel' }));
    expect((await savedImages(create))[1].tiles).toEqual({ first: 1, width: 1, height: 1 });
  });

  it('REQ-020 adds a map of a tile size that an image has, and saves it', async () => {
    const { create } = downloads();
    const town = JSON.parse(TOWN_WITH_MAP);
    town.images[0].tiles = { first: 7, width: 2, height: 1 };
    town.maps = [];
    await openTown(JSON.stringify(town));
    await saved();
    chooseMenuItem('Add Map…');
    const field = (label: string) => openDialog().getByLabelText<HTMLInputElement>(label);
    expect(['Name', 'Width in tiles', 'Height in tiles'].map((label) => field(label).value)).toEqual([
      'Map 1',
      '32',
      '32',
    ]);
    expect(
      openDialog()
        .getAllByRole('option')
        .map(({ textContent }) => textContent),
    ).toEqual(['2 × 1 px', '1 × 1 px']);
    expect(addMapRefusal()).toEqual([undefined, false]);
    fillField('Width in tiles', '0');
    expect(addMapRefusal()).toEqual([expect.stringMatching(/from 1 to 1024 tiles/), true]);
    fillField('Name', 'Town');
    fillField('Width in tiles', '3');
    fillField('Height in tiles', '2');
    fireEvent.change(openDialog().getByLabelText('Tile size'), {
      target: { value: openDialog().getByRole<HTMLOptionElement>('option', { name: '2 × 1 px' }).value },
    });
    await confirm('Add map');
    await shownCanvas(6);
    expect(location.pathname).toMatch(/^\/maps\/[0-9a-f-]{36}$/);
    manage();
    expect(card('Town').getByRole('link').textContent).toBe('Town3 × 2 tiles · 6 × 2 px');
    const [map] = await savedMaps(create);
    expect(map).toMatchObject({ name: 'Town', width: 3, height: 2, tile_width: 2, tile_height: 1 });
    expect(warnsOnClose()).toBe(false);
  });

  it.each(['Width in tiles', 'Height in tiles'])(
    'REQ-020 takes 256 tiles of 16 pixels, and no more, as %s',
    async (side) => {
      const town = JSON.parse(TOWN_PROJECT);
      Object.assign(town.images[1], { width: 16, height: 16, tiles: { first: 1, width: 16, height: 16 } });
      for (const { cels } of town.images[1].frames) for (const cel of cels) cel.pixels = '00'.repeat(256);
      await openTown(JSON.stringify(town));
      chooseMenuItem('Add Map…');
      fillField(side, '256');
      expect(addMapRefusal()).toEqual([undefined, false]);
      fillField(side, '257');
      expect(addMapRefusal()).toEqual([
        expect.stringMatching(/4112.* at most 256 × 256 tiles of 16 × 16 pixels fit/),
        true,
      ]);
      fillField(side, '256');
      expect(addMapRefusal()).toEqual([undefined, false]);
    },
  );

  it('REQ-020 says how to get tiles instead of asking for a map without them', async () => {
    await openTown();
    chooseMenuItem('Add Map…');
    expect([screen.getByRole('alert').textContent, screen.queryByRole('dialog')]).toEqual([
      'No image is used as tiles yet. Choose Tiles… on an image first',
      null,
    ]);
  });

  it('tells why an image cannot be deleted without asking to confirm', async () => {
    const locked = structuredClone(JSON.parse(TOWN_PROJECT));
    locked.images[1].layers[1].locked = true;
    await openTown(JSON.stringify(locked));
    chooseMenuItem('Delete…', cardNode('Tree'));
    expect((await screen.findByRole('alert')).textContent).toMatch(/while a layer is locked .*Leaves/);
    expect([screen.queryByRole('dialog'), cardNames()]).toEqual([null, ['Hero', 'Tree']]);
    await askToDelete('Hero');
    expect(screen.queryByRole('alert')).toBeNull();
    await confirm('Delete');
    chooseMenuItem('Delete…', cardNode('Tree'));
    expect((await screen.findByRole('alert')).textContent).toMatch(/while a layer is locked .*Leaves/);
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});

it.each([
  ['Town', ['Hero'], 'Town'],
  ['Town', ['Hero', 'Tree/1'], 'Town-Hero'],
  ['Town', ['a:b', 'Tree'], 'Town-a_b'],
  ['x'.repeat(70), ['Hero', 'Tree'], `${'x'.repeat(55)}-Hero`],
  ['x'.repeat(70), ['y'.repeat(70), 'Tree'], `${'x'.repeat(29)}-${'y'.repeat(30)}`],
  ['x'.repeat(70), ['😀'.repeat(31), 'Tree'], `${'x'.repeat(29)}-${'😀'.repeat(30)}`],
])('REQ-032 names what is exported from the project "%s" with the images %j "%s"', async (project, images, stem) => {
  await core.loadCore();
  const editor = projectWithImage(project, 1, 1, new Uint8Array(4));
  onTestFinished(() => editor.free());
  const [first] = editor.images();
  editor.renameItem(first, images[0]);
  for (const name of images.slice(1)) editor.addImage(name, 1, 1, new Uint8Array(4));
  expect(exportStem(editor, first)).toBe(stem);
});

function addMapRefusal() {
  return [
    openDialog().queryByRole('alert')?.textContent,
    openDialog().getByRole<HTMLButtonElement>('button', { name: 'Add map' }).disabled,
  ];
}

async function openVillage(json = TOWN_WITH_MAP, width = 3) {
  const { painted } = await openTown(json);
  fireEvent.click(card('Village').getByRole('link'));
  return { painted, canvas: await shownCanvas(width) };
}

function townWithTiles(width: number, height: number) {
  const town = JSON.parse(TOWN_WITH_MAP);
  const [{ cells }] = town.maps;
  Object.assign(town.maps[0], { tile_width: width, tile_height: height });
  cells[0].rows = [
    [0, 0, 0],
    [0, 0, 0],
  ];
  town.images[0].tiles = null;
  town.images[1].tiles = { first: 1, width, height };
  return town;
}

async function placedRows(create: ReturnType<typeof downloads>['create']) {
  manage();
  const [{ cells }] = await savedMaps(create);
  return cells.map(({ rows }: { rows: number[][] }) => rows);
}

function tileSheet(name = 'Tree') {
  const found = screen.getByRole('application', { name: `Tiles of ${name}` });
  acceptPointers(found);
  return found;
}

function chooseImage(name: string) {
  const select = screen.getByRole<HTMLSelectElement>('combobox', { name: 'Tiles' });
  const option = within(select).getByRole<HTMLOptionElement>('option', { name });
  fireEvent.change(select, { target: { value: option.value } });
}

function chooseTiles(from: [number, number], to = from) {
  fireEvent.pointerDown(tileSheet(), at(...from));
  fireEvent.pointerMove(tileSheet(), at(...to));
  fireEvent.pointerUp(tileSheet(), at(...to));
}

function chosen() {
  const link = within(screen.getByRole('group', { name: 'Tiles to place' })).getByRole('link');
  return [link.textContent, link.getAttribute('href'), screen.getByRole('status').textContent];
}

function toolStates() {
  return ['Pencil', 'Eraser', 'Line', 'Rectangle', 'Fill', 'Tile picker', 'Select']
    .filter((name) => !button(name).matches(':disabled'))
    .map((name) => name + (button(name).getAttribute('aria-pressed') === 'true' ? '*' : ''));
}

function cellsOf(label: 'Cells to change' | 'Selection') {
  const found = screen.queryByLabelText(label);
  if (!found) return null;
  const { left, top, width, height } = found.style;
  return [left, top, width, height].map((length) => parseFloat(length) / 16);
}

function drag(canvas: HTMLElement, from: [number, number], to: [number, number]) {
  fireEvent.pointerDown(canvas, at(...from));
  fireEvent.pointerMove(canvas, at(...to));
  fireEvent.pointerUp(canvas, at(...to));
}

describe('REQ-020 the page of a map', () => {
  it.each([
    [2, 1],
    [1, 2],
  ])('shows the map and the images cut to tiles of its size, not one cut to %i × %i', async (width, height) => {
    const town = JSON.parse(TOWN_WITH_MAP);
    Object.assign(town.images[0], { width, height, tiles: { first: 7, width, height } });
    town.maps[0].cells[0].rows = [
      [1, 0, 0],
      [0, 0, 2],
    ];
    const { painted } = await openVillage(JSON.stringify(town));
    expect(location.pathname).toBe(`/maps/${VILLAGE.id}`);
    expect(screen.getByRole('banner').textContent).toMatch(/^☰Town\/Village3 × 2 tiles · 3 × 2 px/);
    expect(document.title).toBe('Village – Town – chiyogami');
    expect(painted(screen.getByLabelText<HTMLCanvasElement>('Canvas'))).toEqual([5]);
    expect(screen.getAllByRole('option').map(({ textContent }) => textContent)).toEqual(['Tree']);
    expect(chosen()).toEqual(['Tree', `/images/${TREE}`, '1 tile, column 1, row 1']);
    expect(toolStates()).toEqual(['Pencil*', 'Eraser', 'Line', 'Rectangle', 'Fill', 'Tile picker', 'Select']);
    expect(layerOrder()).toEqual(['Ground']);
  });

  it('zooms by the buttons beside the zoom', async () => {
    await openVillage();
    const before = parseInt(screen.getByLabelText('Zoom').textContent ?? '');
    fireEvent.click(button('Zoom out'));
    expect(parseInt(screen.getByLabelText('Zoom').textContent ?? '')).toBeLessThan(before);
    fireEvent.click(button('Zoom in'));
    expect(screen.getByLabelText('Zoom').textContent).toBe(`${before}×`);
    fireEvent.click(button('Zoom out'));
    fireEvent.click(button('Reset'));
    expect(screen.getByLabelText('Zoom').textContent).toBe(`${before}×`);
    expect(screen.getAllByRole('scrollbar')).toHaveLength(2);
  });

  it('REQ-009 places a tile on the cell under the pointer after a scrollbar was dragged', async () => {
    const { create } = downloads();
    const { canvas } = await openVillage();
    const { box } = layOut(canvas);
    box.width = 100;
    resizeViewport();
    for (let step = 0; step < 3; step++) fireEvent.keyDown(document, { key: '+' });
    const bar = scrollbar('horizontal');
    fireEvent.pointerDown(bar, { pointerId: 1, button: 0, clientX: 50 });
    fireEvent.pointerUp(bar, { pointerId: 1, button: 0, clientX: 100 });
    expect(placeOf(canvas)).toEqual(['48×', '-22px', '0px']);
    const point = { pointerId: 1, button: 0, clientX: box.left + 10, clientY: box.top + box.height / 2 + 24 };
    fireEvent.pointerDown(canvas, point);
    fireEvent.pointerUp(canvas, point);
    expect(await placedRows(create)).toEqual([
      [
        [8, 1, 0],
        [0, 7, 7],
      ],
    ]);
  });

  it('REQ-004 names each tool with its shortcut in the order of the image page, without flips and turns', async () => {
    await openVillage();
    const tools = [
      'Undo (Ctrl+Z)',
      'Redo (Ctrl+Y)',
      'Pencil (N)',
      'Fill (Shift+B)',
      'Eraser (Shift+E)',
      'Line (L)',
      'Rectangle (U)',
      'Tile picker (O)',
      'Select (R)',
    ];
    expect(toolbarTitles()).toEqual(tools);
    fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
    expect(toolbarTitles()).toEqual([...tools, 'Cut (Ctrl+X)', 'Copy (Ctrl+C)', 'Paste (Ctrl+V)', 'Delete (Delete)']);
    expect([cellsOf('Selection'), toolStates().at(-1)]).toEqual([[0, 0, 3, 2], 'Select*']);
  });

  it('REQ-004 moves the cells chosen by a drag with the pointer and the arrow keys, and undoes it at once', async () => {
    const { create } = downloads();
    const { canvas, painted } = await openVillage();
    fireEvent.keyDown(document, { key: 'r' });
    drag(canvas, [0, 0], [1, 1]);
    expect(cellsOf('Selection')).toEqual([0, 0, 2, 2]);
    drag(canvas, [0, 0], [1, 0]);
    pressKey('ArrowDown');
    expect([cellsOf('Selection'), button('Redo').matches(':disabled')]).toEqual([[1, 1, 2, 2], true]);
    expect(screen.getByText('Enter to apply · Esc to cancel')).toBeDefined();
    pressKey('Enter');
    expect(cellsOf('Selection')).toBeNull();
    fireEvent.click(button('Undo'));
    expect([painted(canvas), button('Undo').matches(':disabled')]).toEqual([[5], true]);
    fireEvent.click(button('Redo'));
    expect(await placedRows(create)).toEqual([
      [
        [0, 0, 0],
        [0, 8, 1],
      ],
    ]);
  });

  it('REQ-004 cuts cells, pastes them on another layer, applies them by a press outside, and clears others', async () => {
    const { create } = downloads();
    const { canvas } = await openVillage();
    fireEvent.click(button('Add layer'));
    fireEvent.click(button('Ground'));
    fireEvent.keyDown(document, { key: 'r' });
    drag(canvas, [0, 0], [1, 0]);
    pressKey('x', { ctrlKey: true });
    fireEvent.click(button('Layer 2'));
    pressKey('v', { ctrlKey: true });
    pressKey('ArrowRight');
    click(canvas, 0, 1);
    expect(cellsOf('Selection')).toBeNull();
    fireEvent.click(button('Ground'));
    drag(canvas, [2, 1], [2, 1]);
    pressKey('Delete');
    expect(await placedRows(create)).toEqual([
      [
        [0, 0, 0],
        [0, 6, 0],
      ],
      [
        [0, 8, 1],
        [0, 0, 0],
      ],
    ]);
  });

  it.each(['Undo', 'Escape'])('REQ-004 puts floating cells back on %s', async (cancel) => {
    const { canvas, painted } = await openVillage();
    pressKey('a', { ctrlKey: true });
    drag(canvas, [0, 0], [1, 0]);
    expect(painted(canvas)).toEqual([]);
    if (cancel === 'Undo') fireEvent.click(button('Undo'));
    else pressKey('Escape');
    expect([painted(canvas), cellsOf('Selection'), button('Undo').matches(':disabled')]).toEqual([[5], null, true]);
  });

  it.each<[string, (canvas: HTMLElement) => void, boolean]>([
    ['puts floating cells back on Undo', () => pressKey('z', { ctrlKey: true }), false],
    ['puts floating cells back on Escape', () => pressKey('Escape'), false],
    [
      'keeps cells floating on the loss of the pointer',
      (canvas) => fireEvent.lostPointerCapture(canvas, at(0, 0)),
      true,
    ],
  ])('REQ-004 and REQ-009 %s during a pan', async (_what, interrupt, isKept) => {
    const { canvas, painted } = await openVillage();
    pressKey('a', { ctrlKey: true });
    drag(canvas, [0, 0], [1, 0]);
    fireEvent.pointerDown(canvas, { ...at(0, 0), button: 1 });
    interrupt(canvas);
    expect([painted(canvas), cellsOf('Selection')]).toEqual(isKept ? [[], [1, 0, 3, 2]] : [[5], null]);
    pressKey('ArrowLeft');
    expect(cellsOf('Selection')).toEqual(isKept ? [0, 0, 3, 2] : null);
  });

  it.each<[string, () => void, boolean]>([
    ['another layer', () => fireEvent.click(button('Layer 2')), false],
    ['a change to a layer', () => fireEvent.click(button('Visible — Layer 2')), false],
    ['the dialog of a layer', () => fireEvent.click(button('Edit — Layer 2…')), false],
    ['another tool', () => fireEvent.click(button('Pencil')), false],
    ['another paste', () => fireEvent.click(button('Paste')), true],
    ['other tiles', () => chooseTiles([1, 1]), false],
    ['another image', () => chooseImage('Hero'), false],
    ['the export', () => chooseMenuItem('Export map…'), false],
  ])('REQ-004 applies floating cells before %s', async (_what, choose, isPasted) => {
    await openVillage();
    chooseImage('Tree');
    fireEvent.click(button('Add layer'));
    fireEvent.click(button('Ground'));
    pressKey('a', { ctrlKey: true });
    pressKey('c', { ctrlKey: true });
    pressKey('v', { ctrlKey: true });
    pressKey('ArrowRight');
    const commit = vi.spyOn(core.WasmEditor.prototype, 'commit');
    choose();
    expect(commit).toHaveBeenCalledOnce();
    expect([cellsOf('Selection') !== null, screen.queryByRole('alert')]).toEqual([isPasted, null]);
  });

  it('REQ-004 keeps the selection while other tiles are chosen, and ends it with the pencil for several', async () => {
    await openVillage();
    chooseImage('Tree');
    pressKey('a', { ctrlKey: true });
    chooseTiles([1, 1]);
    expect([cellsOf('Selection'), toolStates().at(-1)]).toEqual([[0, 0, 3, 2], 'Select*']);
    chooseTiles([0, 0], [1, 0]);
    expect([cellsOf('Selection'), toolStates()[0]]).toEqual([null, 'Pencil*']);
  });

  it('REQ-004 moves only the floating cells with the arrow keys while the tiles have the focus', async () => {
    await openVillage();
    chooseImage('Tree');
    pressKey('a', { ctrlKey: true });
    tileSheet().focus();
    pressKey('ArrowRight');
    expect([cellsOf('Selection')?.[0], chosen()[2]]).toEqual([0, '1 tile, column 2, row 1']);
    pressKey('c', { ctrlKey: true });
    pressKey('v', { ctrlKey: true });
    pressKey('ArrowRight');
    pressKey('ArrowRight', { shiftKey: true });
    expect([cellsOf('Selection')?.[0], chosen()[2]]).toEqual([1, '1 tile, column 2, row 1']);
    pressKey('Enter');
    pressKey('ArrowRight');
    expect([cellsOf('Selection'), chosen()[2]]).toEqual([null, '1 tile, column 3, row 1']);
  });

  it('REQ-004 drops cells that are too large to be saved, and tells why', LARGE_PROJECT, async () => {
    const { canvas, painted } = await openVillage(townWithMapAsLargeAsCanBeSaved());
    fireEvent.keyDown(document, { key: 'r' });
    drag(canvas, [0, 0], [0, 0]);
    pressKey('c', { ctrlKey: true });
    const draw = vi.spyOn(core.WasmEditor.prototype, 'mapRgba');
    const waysToApply: [string, () => void][] = [
      ['Enter', () => pressKey('Enter')],
      ['a press outside', () => click(canvas, 0, 1)],
      ['another tool', () => fireEvent.click(button('Pencil'))],
      ['another layer', () => fireEvent.click(button('Ground'))],
      ['Ctrl+A', () => pressKey('a', { ctrlKey: true })],
      ['a new layer', () => fireEvent.click(button('Add layer'))],
    ];
    for (const [way, apply] of waysToApply) {
      pressKey('v', { ctrlKey: true });
      const moves = 2 - (cellsOf('Selection')?.[0] ?? 0);
      for (let move = 0; move < moves; move += 1) pressKey('ArrowRight');
      expect([cellsOf('Selection'), screen.queryByRole('alert')], way).toEqual([[2, 0, 1, 1], null]);
      draw.mockClear();
      apply();
      const reason = 'with these tiles the project would exceed the 16 MiB limit of its file';
      expect(screen.getByRole('alert').textContent, way).toBe(reason);
      expect(layerOrder(), way).toEqual(['Ground']);
      const isUndoDisabled = button('Undo').matches(':disabled');
      expect([cellsOf('Selection'), toolStates().at(-1), isUndoDisabled], way).toEqual([null, 'Select*', true]);
      expect(draw, way).toHaveBeenCalledWith(VILLAGE.id, 2, 0, 1, 1);
      expect(painted(canvas), way).toEqual([5]);
    }
  });

  it(
    'REQ-033 leaves a map with cells too large to be saved, and tells why on the next page',
    LARGE_PROJECT,
    async () => {
      const { create } = downloads();
      const { canvas } = await openVillage(townWithMapAsLargeAsCanBeSaved());
      fireEvent.keyDown(document, { key: 'r' });
      drag(canvas, [0, 0], [0, 0]);
      pressKey('c', { ctrlKey: true });
      pressKey('v', { ctrlKey: true });
      pressKey('ArrowRight');
      pressKey('ArrowRight');
      manage();
      expect(screen.getByRole('alert').textContent).toContain('these tiles the project would exceed the 16 MiB');
      expect((await savedMaps(create))[0].cells[0].rows[0]).toEqual([71, 1, 0]);
      fireEvent.click(card('Village').getByRole('link'));
      await shownCanvas(3);
      expect([button('Undo').matches(':disabled'), screen.queryByRole('group', { name: 'Selection tools' })]).toEqual([
        true,
        null,
      ]);
    },
  );

  it('places a tile by a press, erases it, and undoes and redoes each by its button or key', async () => {
    const { create } = downloads();
    const { canvas } = await openVillage();
    click(canvas, 2, 0);
    fireEvent.click(button('Eraser'));
    fireEvent.pointerDown(canvas, at(0, 0));
    fireEvent.pointerMove(canvas, at(2, 0));
    fireEvent.pointerUp(canvas, at(2, 0));
    fireEvent.click(button('Undo'));
    fireEvent.keyDown(document, { key: 'z', ctrlKey: true });
    expect([button('Undo'), button('Redo')].map((entry) => entry.matches(':disabled'))).toEqual([true, false]);
    fireEvent.keyDown(document, { key: 'y', ctrlKey: true });
    expect(await placedRows(create)).toEqual([
      [
        [8, 1, 7],
        [0, 6, 7],
      ],
    ]);
    await saved();
  });

  it('draws again only the cells that a stroke changed', async () => {
    const { canvas } = await openVillage(JSON.stringify(townWithTiles(2, 1)), 6);
    const draw = canvasApi();
    fireEvent.pointerDown(canvas, at(1, 1));
    expect(draw.mock.calls).toEqual([[expect.objectContaining({ width: 2 }), 2, 1]]);
    fireEvent.pointerUp(canvas, at(1, 1));
  });

  it('places the tiles chosen by a drag in one step, with the pencil only', async () => {
    const { create } = downloads();
    const { canvas } = await openVillage();
    fireEvent.click(button('Eraser'));
    chooseImage('Tree');
    expect(chosen()).toEqual(['Tree', `/images/${TREE}`, '1 tile, column 1, row 1']);
    chooseTiles([0, 0], [0, 1]);
    expect(toolStates()[0]).toBe('Pencil*');
    fireEvent.click(button('Eraser'));
    chooseTiles([2, 1], [1, 0]);
    expect(chosen()[2]).toBe('2 × 2 tiles, column 2, row 1');
    expect(toolStates()).toEqual(['Pencil*', 'Eraser', 'Tile picker', 'Select']);
    expect(button('Line').title).toBe('Line (L) — Choose one tile to use this');
    fireEvent.keyDown(document, { key: 'l' });
    expect(toolStates()[0]).toBe('Pencil*');
    click(canvas, 1, 0);
    click(canvas, 0, 0);
    fireEvent.click(button('Undo'));
    chooseTiles([0, 0]);
    expect(toolStates()).toEqual(['Pencil*', 'Eraser', 'Line', 'Rectangle', 'Fill', 'Tile picker', 'Select']);
    expect(await placedRows(create)).toEqual([
      [
        [8, 2, 3],
        [0, 5, 6],
      ],
    ]);
  });

  it('REQ-033 picks a tile of the map, and leads to its image', async () => {
    const { canvas } = await openVillage();
    expect(chosen()[0]).toBe('Hero');
    fireEvent.keyDown(document, { key: 'o' });
    click(canvas, 1, 1);
    expect(chosen()).toEqual(['Tree', `/images/${TREE}`, '1 tile, column 3, row 2']);
    expect(tileSheet()).toBeDefined();
    click(canvas, 2, 0);
    expect([chosen()[2], screen.queryByRole('alert')]).toEqual(['1 tile, column 3, row 2', null]);
    expect(button('Undo')).toHaveProperty('disabled', true);
    fireEvent.click(screen.getByRole('link', { name: 'Tree' }));
    expect(location.pathname).toBe(`/images/${TREE}`);
    await screen.findByRole('group', { name: /^Palette/ });
  });

  it('chooses the tile under the pointer in an image with pixels left over at the bottom', async () => {
    const town = townWithTiles(1, 2);
    town.images[1].height = 5;
    for (const { cels } of town.images[1].frames) for (const cel of cels) cel.pixels = '00'.repeat(15);
    await openVillage(JSON.stringify(town));
    const { height, top } = tileSheet().getBoundingClientRect();
    fireEvent.pointerDown(tileSheet(), { ...at(0, 0), clientY: top + 0.45 * height });
    expect(chosen()[2]).toBe('1 tile, column 1, row 2');
  });

  it('chooses tiles with the arrow keys, and more of them with Shift', async () => {
    await openVillage();
    chooseImage('Tree');
    expect(tileSheet().tabIndex).toBe(0);
    const press = (key: string, shiftKey = false) => {
      fireEvent.keyDown(tileSheet(), { key, shiftKey });
      return chosen()[2];
    };
    expect(press('ArrowRight')).toBe('1 tile, column 2, row 1');
    expect(tileSheet().querySelector<HTMLElement>('.chosen-tiles')?.style.top).toBe('0px');
    expect(press('ArrowUp')).toBe('1 tile, column 2, row 1');
    expect(press('ArrowDown', true)).toBe('1 × 2 tiles, column 2, row 1');
    expect(press('ArrowLeft', true)).toBe('2 × 2 tiles, column 1, row 1');
    expect(press('ArrowLeft', true)).toBe('2 × 2 tiles, column 1, row 1');
    expect(press('ArrowRight')).toBe('1 tile, column 2, row 2');
  });

  it('frames the cells under the pointer that the tool would change', async () => {
    const { canvas } = await openVillage();
    expect(cellsOf('Cells to change')).toBeNull();
    chooseImage('Tree');
    chooseTiles([0, 0], [1, 0]);
    fireEvent.pointerMove(canvas, at(1, 1));
    expect([cellsOf('Cells to change'), screen.getByLabelText('Cell').textContent]).toEqual([[1, 1, 2, 1], '1, 1']);
    fireEvent.click(button('Eraser'));
    expect(cellsOf('Cells to change')).toEqual([1, 1, 1, 1]);
    fireEvent.click(button('Select'));
    expect(cellsOf('Cells to change')).toBeNull();
    fireEvent.click(button('Eraser'));
    fireEvent.pointerLeave(canvas);
    expect(cellsOf('Cells to change')).toBeNull();
  });

  it('REQ-010 renames and deletes a layer of the map in its dialog, which tells why one stays', async () => {
    await openVillage();
    fireEvent.click(button('Add layer'));
    const { type, press } = openLayer('Ground');
    type('Sea');
    press('Save changes');
    await dialogClosed();
    expect(layerOrder()).toEqual(['Layer 2', 'Sea']);
    await deleteLayer('Layer 2');
    expect(button('Sea').getAttribute('aria-pressed')).toBe('true');
    const last = openLayer('Sea');
    last.press('Delete layer');
    await vi.waitFor(() => expect(last.issue()).toMatch(/last layer/));
    last.press('Cancel');
    fireEvent.click(button('Undo'));
    expect(layerOrder()).toEqual(['Layer 2', 'Sea']);
  });

  it('edits the layers of the map, and draws on the chosen one', async () => {
    const { create } = downloads();
    const { canvas } = await openVillage();
    fireEvent.click(button('Add layer'));
    expect(layerOrder()).toEqual(['Layer 2', 'Ground']);
    expect(button('Layer 2').getAttribute('aria-pressed')).toBe('true');
    click(canvas, 0, 1);
    fireEvent.click(button('Visible — Layer 2'));
    click(canvas, 0, 1);
    expect(screen.getByRole('alert').textContent).toMatch(/hidden/);
    fireEvent.click(button('Undo'));
    fireEvent.click(button('Ground'));
    click(canvas, 0, 1);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(await placedRows(create)).toEqual([
      [
        [8, 1, 0],
        [7, 6, 7],
      ],
      [
        [0, 0, 0],
        [7, 0, 0],
      ],
    ]);
  });

  it.each([
    ['Escape', () => fireEvent.keyDown(document, { key: 'Escape' })],
    ['Undo', () => fireEvent.click(button('Undo'))],
    ['the loss of the pointer', (canvas: HTMLElement) => fireEvent.pointerCancel(canvas, at(2, 0))],
    ['leaving the page', manage],
  ])('drops a stroke by %s', async (_way, drop) => {
    const { create } = downloads();
    const { canvas } = await openVillage();
    fireEvent.pointerDown(canvas, at(2, 0));
    drop(canvas);
    if (location.pathname !== '/') {
      expect(button('Undo')).toHaveProperty('disabled', true);
      fireEvent.pointerUp(canvas, at(2, 0));
      manage();
    }
    expect(await savedMaps(create)).toEqual([VILLAGE]);
  });

  it('REQ-033 forgets the history once it is left', async () => {
    const { canvas } = await openVillage();
    click(canvas, 2, 0);
    manage();
    fireEvent.click(card('Village').getByRole('link'));
    await shownCanvas(3);
    expect(button('Undo')).toHaveProperty('disabled', true);
    openDrawer();
    expect(drawerEntries()[2]).toEqual(['Village3 × 2 tiles · 3 × 2 px', 'page']);
  });

  it('REQ-019 says that no image has tiles of its size', async () => {
    const town = JSON.parse(TOWN_WITH_MAP);
    town.maps[0].cells[0].rows = [
      [0, 0, 0],
      [0, 0, 0],
    ];
    for (const image of town.images) image.tiles = null;
    await openVillage(JSON.stringify(town));
    expect(screen.getByText('No image is cut into 1 × 1 px tiles.')).toBeDefined();
    expect([toolStates(), screen.queryByRole('group', { name: 'Tiles to place' })]).toEqual([[], null]);
  });
});

function exportDialog() {
  const dialog = openDialog();
  return [
    ...dialog.getAllByRole('listitem').map(({ textContent }) => textContent),
    ...[...document.querySelectorAll('dialog[open] form > p')].map(({ textContent }) => textContent),
  ];
}

function mapPreview() {
  return screen.getByLabelText<HTMLCanvasElement>('Map preview');
}

function hiding(...hidden: string[]) {
  const town = JSON.parse(TOWN_WITH_MAP);
  const [map] = town.maps;
  for (const [index, name] of ['Roofs', 'Notes', 'Signs'].entries()) {
    const id = `00000000-0000-4000-8000-00000000004${index}`;
    map.layers.push({ id, name, visible: !hidden.includes(name), locked: false });
    map.cells.push({ layer_id: id, rows: EMPTY_ROWS });
  }
  return JSON.stringify(town);
}

describe('REQ-021 Export map', () => {
  it('downloads the files of the core in one ZIP and changes nothing', async () => {
    const tools = agent();
    const { canvas, painted } = await openVillage();
    const { pass } = animationFrames();
    const { names, create } = downloads();
    const files = vi.spyOn(core.WasmEditor.prototype, 'mapFiles');
    click(canvas, 2, 0);
    const before = tools.everything();
    chooseMenuItem('Export map…');
    expect(exportDialog()).toEqual([
      'map.tmj: the map for Tiled, with its layer',
      'map.png: the visible layers as one picture',
      'map-tiles-1.png: the tiles of Tree',
      'map-tiles-2.png: the tiles of Hero',
      'Village · 3 × 2 tiles · 3 × 2 px',
      'Town-Village.zip contains:',
    ]);
    expect(painted(mapPreview())).toEqual(painted(canvas));
    fireEvent.click(button('Export ZIP'));
    expect([button('Exporting…').matches(':disabled'), files.mock.calls]).toEqual([true, []]);
    pass(0);
    await vi.waitFor(() => expect(names).toEqual(['Town-Village.zip']));
    expect(screen.queryByRole('dialog')).toBeNull();
    const zip = new Uint8Array((await create.mock.lastCall?.[0].arrayBuffer()) ?? []);
    expect(unzipSync(zip)).toEqual(Object.fromEntries(files.mock.results[0].value));
    expect(tools.everything()).toEqual(before);
    expect(button('Undo')).toHaveProperty('disabled', false);
  });

  it.each([
    [[], undefined],
    [['Notes'], 'Layer Notes is hidden, so it is not in map.png.'],
    [['Roofs', 'Notes', 'Signs'], 'Layers Roofs, Notes, and Signs are hidden, so they are not in map.png.'],
  ])('says which layers are hidden: %j', async (hidden, sentence) => {
    await openVillage(hiding(...hidden));
    chooseMenuItem('Export map…');
    expect(exportDialog()[0]).toBe('map.tmj: the map for Tiled, with all 4 layers');
    expect(exportDialog()[6]).toBe(sentence);
  });

  it('says that no tiles are placed', async () => {
    const town = JSON.parse(TOWN_WITH_MAP);
    town.maps[0].cells[0].rows = EMPTY_ROWS;
    await openVillage(JSON.stringify(town));
    chooseMenuItem('Export map…');
    expect(exportDialog().slice(1)).toEqual([
      'map.png: the visible layers as one picture',
      'Village · 3 × 2 tiles · 3 × 2 px',
      'Town-Village.zip contains:',
      'No tiles are placed, so map.png is empty.',
    ]);
  });

  it('names the map in the file although the project has one image', async () => {
    const town = JSON.parse(TOWN_WITH_MAP);
    town.images.pop();
    town.maps[0].cells[0].rows = [
      [0, 0, 7],
      [0, 0, 0],
    ];
    await openVillage(JSON.stringify(town));
    chooseMenuItem('Export map…');
    expect(openDialogText()).toContain('Town-Village.zip contains:');
  });

  it('keeps the dialog open with the reason when the export fails, and can be tried again', async () => {
    await openVillage();
    const { pass } = animationFrames();
    const { names } = downloads();
    vi.spyOn(core.WasmEditor.prototype, 'mapFiles').mockImplementationOnce(() => {
      throw new Error('no memory');
    });
    chooseMenuItem('Export map…');
    fireEvent.click(button('Export ZIP'));
    pass(0);
    expect((await screen.findByRole('alert')).textContent).toBe('no memory');
    fireEvent.click(button('Export ZIP'));
    expect(screen.queryByRole('alert')).toBeNull();
    pass(0);
    await vi.waitFor(() => expect(names).toEqual(['Town-Village.zip']));
  });

  it('cannot be opened while tiles are being placed', async () => {
    const { canvas } = await openVillage();
    fireEvent.pointerDown(canvas, at(2, 0));
    expect(button('Tiles menu')).toHaveProperty('disabled', true);
    fireEvent.pointerUp(canvas, at(2, 0));
    expect(button('Tiles menu')).toHaveProperty('disabled', false);
  });
});

describe('REQ-032 editing the second image', () => {
  it('edits, shows and exports only that image, while the page tools read both', async () => {
    const { create, names } = downloads();
    const { call } = agent();
    const { canvas, painted } = await openTree();
    expect([canvas.width, canvas.height, painted(canvas)]).toEqual([3, 2, [1]]);
    expect(screen.getByRole('banner').textContent).toContain('3 × 2 px');
    const hero = () => [call('get_project').answer.images?.[0], call('preview_image', { image: HERO, scale: 1 }).image];
    const tree = () => call('get_project').answer.images?.[1];
    const before = [hero(), tree()];
    const edit = (change: () => void) => {
      const [unedited, revision] = [tree(), call('get_project').answer.revision];
      change();
      expect(hero()).toEqual(before[0]);
      expect(call('get_project').answer.revision).not.toBe(revision);
      return expect(tree()).not.toEqual(unedited);
    };

    click(canvas, 2, 1);
    expect(painted(canvas)).toEqual([1, 5]);
    expect(painted(frameThumbnail(1))).toEqual([1, 5]);
    const [trunk, leaves] = TOWN[1].layers.map(({ id }) => id);
    const pixels = (layer: string) =>
      call('get_pixels', { frame: TOWN[1].frames[0].id, layer, x: 0, y: 0, width: 3, height: 2 });
    expect(pixels(trunk).answer.rows).toEqual(['000200', '000001']);
    fireEvent.click(button('Color picker'));
    click(canvas, 1, 0);
    expect(button('Color 2').getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(button('Pencil'));

    edit(() => openColor('Add color').save());
    await dialogClosed();
    for (const name of ['Hide — Trunk', 'Add layer', 'Move down', 'Duplicate', 'Move right', 'Delete frame'])
      edit(() => fireEvent.click(name.startsWith('Hide') ? button('Visible — Trunk') : button(name)));
    edit(() => {
      const { type, press } = openLayer('Trunk');
      type('Fog');
      press('Save changes');
    });
    await dialogClosed();
    edit(() => {
      openDurationEdit().valueAsNumber = 90;
      fireEvent.click(button('Save changes'));
    });
    await dialogClosed();
    fireEvent.change(rangeSelect(), { target: { value: 'same' } });
    chooseMenuItem('Edit range…');
    edit(() => fireEvent.click(button('Delete range')));

    while (!button('Undo').matches(':disabled')) fireEvent.click(button('Undo'));
    expect([hero(), tree()]).toEqual(before);
    expect(painted(canvas)).toEqual([1]);
    expect(pixels(leaves).answer.rows).toEqual(['000000', '000000']);

    fireEvent.click(button('Frame 2'));
    expect(painted(canvas)).toEqual([5]);
    chooseMenuItem('Export PNG');
    const png = new Uint8Array((await create.mock.lastCall?.[0].arrayBuffer()) ?? []);
    const picture = core.WasmEditor.importPng('sprite', png).intoEditor();
    const [only] = picture.images();
    expect([picture.width(only), picture.height(only), picture.rgba(only, 0, 2, 1, 1, 1).toHex()]).toEqual([
      3,
      2,
      '778899ff',
    ]);
    picture.free();
    chooseMenuItem('Export sheet…');
    expect(screen.getByRole('dialog').textContent).toContain('2 frames · 3 × 2 px each');
    fireEvent.click(button('Export ZIP'));
    await vi.waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await unzipped(create.mock.lastCall?.[0])).toMatchObject({ size: [6, 2], cells: [[1], [5]] });
    expect(names).toEqual(['Town-Tree.png', 'Town-Tree.zip']);
    manage();
    expect(await savedImages(create)).toEqual(TOWN);
  });

  it('plays the frames of that image for their own times', async () => {
    await openTree();
    const { pass } = animationFrames();
    fireEvent.click(button('Play'));
    pass(0);
    expect(played()).toContain('1');
    pass(60);
    expect(played()).toContain('2');
    pass(60);
    expect(played()).toContain('1');
  });

  it.each([
    ['the link', manage],
    ['the browser back', () => act(() => history.back())],
  ])('settles a floating selection when left by %s, and restores what it saved at its address', async (_way, leave) => {
    const { create } = downloads();
    const { canvas } = await openTree();
    fireEvent.click(button('Select'));
    click(canvas, 1, 0);
    fireEvent.pointerDown(canvas, at(1, 0));
    fireEvent.pointerMove(canvas, at(2, 1));
    leave();
    await leavesTheEditor();
    const settled = await savedImages(create);
    expect(settled[0]).toEqual(TOWN[0]);
    expect(settled[1].frames.map(({ cels }: { cels: { pixels: string }[] }) => cels[0].pixels)).toEqual([
      '000000000002',
      '000000000002',
    ]);
    await saved();
    visit(TREE);
    await shownCanvas(3);
    expect([button('Undo'), button('Redo')].map((entry) => entry.matches(':disabled'))).toEqual([true, true]);
    expect(selectionTools()).toEqual([]);
    cleanup();
    const { call } = agent();
    render(<Page />);
    await screen.findByLabelText('Canvas');
    expect(location.pathname).toBe(`/images/${TREE}`);
    manage();
    expect(await savedImages(create)).toEqual(settled);
    expect(call('get_project').answer.images).toHaveLength(2);
  });

  it('opens another image without passing the images page with nothing of the last one left', async () => {
    const { create } = downloads();
    const { canvas, painted } = await openTree();
    click(canvas, 2, 1);
    fireEvent.click(button('Select'));
    click(canvas, 1, 0);
    fireEvent.click(button('Copy'));
    fireEvent.click(button('Flip horizontal'));
    fireEvent.keyDown(document, { key: 'ArrowRight' });
    visit(HERO);
    const shown = await shownCanvas(2);
    expect([shown.width, shown.height, painted(shown)]).toEqual([2, 1, [0]]);
    expect(screen.queryByLabelText('Selection')).toBeNull();
    expect([button('Undo'), button('Redo')].map((entry) => entry.matches(':disabled'))).toEqual([true, true]);
    expect(selectionTools()).toEqual([]);
    act(() => history.back());
    await vi.waitFor(() => expect(screen.queryByLabelText<HTMLCanvasElement>('Canvas')?.width).toBe(3));
    expect(painted(await shownCanvas(3))).toEqual([2, 5]);
    await saved();
    manage();
    const images = await savedImages(create);
    expect(images[0]).toEqual(TOWN[0]);
    expect(images[1].frames[0].cels[0].pixels).toBe('000002000001');
  });
});

function said() {
  return [screen.queryByRole('status'), screen.queryByRole('alert'), screen.queryByText(/sav(ed|ing)/i)];
}

describe('REQ-011 save notices', () => {
  it('says nothing about ordinary saving on either page', async () => {
    const { canvas } = await workspace();
    const put = vi.spyOn(IDBObjectStore.prototype, 'put');
    const nothing = [null, null, null];
    expect(said()).toEqual(nothing);
    dot(canvas, 0);
    expect([warnsOnClose(), said()]).toEqual([true, nothing]);
    fireEvent(window, new Event('pagehide'));
    expect([warnsOnClose(), said()]).toEqual([true, nothing]);
    await saved();
    expect([savesOf(put), said()]).toEqual([1, nothing]);
    manage();
    expect(said()).toEqual(nothing);
    await openImage();
    fireEvent.click(button('Add layer'));
    manage();
    expect([warnsOnClose(), said()]).toEqual([true, nothing]);
    fireEvent(window, new Event('pagehide'));
    expect([warnsOnClose(), said()]).toEqual([true, nothing]);
    await saved();
    expect([savesOf(put), said()]).toEqual([2, nothing]);
  });

  it('says that it is loading until the project opens or the core fails to start', async () => {
    canvasApi();
    const app = render(<Page />);
    expect(screen.getByRole('status').textContent).toBe('Loading…');
    await screen.findByRole('button', { name: 'New…' });
    expect(screen.queryByRole('status')).toBeNull();
    app.unmount();
    vi.spyOn(core, 'loadCore').mockRejectedValueOnce(new Error('Wasm is blocked'));
    render(<Page />);
    expect((await screen.findByRole('alert')).textContent).toBe('Wasm is blocked');
    expect([screen.queryByRole('status'), screen.queryByRole('button', { name: 'Dismiss' })]).toEqual([null, null]);
  });

  const pages = { images: manage, editor: () => {} };
  it.each(Object.keys(pages) as (keyof typeof pages)[])(
    'tells why a write failed on the %s page and retries',
    async (page) => {
      const { canvas } = await workspace();
      const put = failWrites();
      dot(canvas, 0);
      pages[page]();
      fireEvent(window, new Event('pagehide'));
      await vi.waitFor(() => expect(saveProblem()).toBe('Save failed QuotaExceededError: Full storage'));
      expect(screen.queryByRole('button', { name: 'Dismiss' })).toBeNull();
      fireEvent.click(button('Retry'));
      await vi.waitFor(() => expect(savesOf(put)).toBe(2));
      await vi.waitFor(() => expect(saveProblem()).toBe('Save failed QuotaExceededError: Full storage'));
      expect(warnsOnClose()).toBe(true);
      put.mockRestore();
      fireEvent.click(button('Retry'));
      await saved();
      expect(screen.queryByRole('alert')).toBeNull();
    },
  );

  it('tells that storage or its data cannot be read on the empty screen, and lets both be handled there', async () => {
    const { names } = downloads();
    const { canvas } = await workspace();
    const put = IDBObjectStore.prototype.put;
    vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementationOnce(function (this: IDBObjectStore, _data, key) {
      return put.call(this, new Uint8Array([255]), key);
    });
    dot(canvas, 0);
    await saved();
    cleanup();
    vi.spyOn(indexedDB, 'open').mockImplementationOnce(() => {
      throw new Error('Database access denied');
    });
    render(<Page />);
    await screen.findByRole('button', { name: 'New…' });
    expect(saveProblem()).toBe('Storage unavailable Database access denied');
    fireEvent.click(button('Retry'));
    await vi.waitFor(() => expect(saveProblem()).toMatch(/^Can't open saved data ./));
    fireEvent.click(button('Download saved data'));
    expect(names).toEqual(['autosave.chiyogami.json']);
    fireEvent.click(button('Delete saved data and start fresh'));
    await vi.waitFor(() => expect(saveProblem()).toBeUndefined());
  });
});

function released() {
  return vi.waitFor(async () => expect((await locks.query()).held).toEqual([]));
}

function mapChoices() {
  return [toolStates(), chosen().slice(1), screen.getByLabelText('Zoom').textContent, chosenLayer()];
}

async function townInTwoTabs(json = TOWN_PROJECT) {
  await openTown(json);
  await saved();
  return openTab();
}

describe('REQ-011 another tab', () => {
  beforeEach(() => {
    Object.defineProperty(navigator, 'locks', { value: locks, configurable: true });
  });
  afterEach(async () => {
    cleanup();
    closeTabs();
    await released();
    Reflect.deleteProperty(navigator, 'locks');
  });

  it('waits for the image that the other edits, and opens it with what was drawn there', async () => {
    const other = await townInTwoTabs();
    await other.open(HERO);
    fireEvent.click(card('Hero').getByRole('link'));
    await screen.findByText('This image is open in another tab. It will open here when you leave it there.', {
      selector: '[role="status"]',
    });
    expect(screen.queryByLabelText('Canvas')).toBeNull();
    other.draw(HERO, 1);
    other.save.leave();
    const canvas = await shownCanvas(2);
    fireEvent.click(button('Color 0'));
    click(canvas, 0, 0);
    const { create } = downloads();
    manage();
    const [hero] = await savedImages(create);
    expect(hero.frames[0].cels[0].pixels).toBe('0001');
  });

  it('waits for the map that the other edits, and opens it with what was placed there', async () => {
    const other = await townInTwoTabs(TOWN_WITH_MAP);
    await other.open(VILLAGE.id);
    fireEvent.click(card('Village').getByRole('link'));
    await screen.findByText('This map is open in another tab. It will open here when you leave it there.');
    other.place(VILLAGE.id, 2);
    other.save.leave();
    const canvas = await shownCanvas(3);
    fireEvent.keyDown(document, { key: 'o' });
    click(canvas, 2, 0);
    expect(chosen()[0]).toBe('Tree');
  });

  it('REQ-020 adds a map of the tile size chosen in the open dialog, though the other used no image as tiles meanwhile', async () => {
    const town = JSON.parse(TOWN_WITH_MAP);
    town.images[0].tiles = { first: 7, width: 2, height: 1 };
    town.maps = [];
    const other = await townInTwoTabs(JSON.stringify(town));
    chooseMenuItem('Add Map…');
    const { value } = openDialog().getByRole<HTMLOptionElement>('option', { name: '1 × 1 px' });
    fireEvent.change(openDialog().getByLabelText('Tile size'), { target: { value } });
    fillField('Width in tiles', '3');
    await other.save.change((editor) => {
      for (const image of [HERO, TREE]) editor.setTileSize(image);
      editor.renameItem(TREE, 'Oak');
    });
    await vi.waitFor(() => expect(cardNames()).toEqual(['Hero', 'Oak']));
    await confirm('Add map');
    await shownCanvas(3);
    const { create } = downloads();
    manage();
    expect(await savedMaps(create)).toMatchObject([{ width: 3, height: 32, tile_width: 1, tile_height: 1 }]);
    expect((await savedImages(create)).map(({ tiles }: { tiles: unknown }) => tiles)).toEqual([null, null]);
  });

  it('shows on the open map what the other drew and renamed, with the tool, the tile, the layer and the zoom as they were', async () => {
    const { painted } = await openTown(TOWN_WITH_MAP);
    await saved();
    const other = await openTab();
    fireEvent.click(card('Village').getByRole('link'));
    const canvas = await shownCanvas(3);
    chooseImage('Tree');
    click(canvas, 2, 0);
    fireEvent.click(button('Add layer'));
    chooseTiles([1, 1], [2, 1]);
    fireEvent.keyDown(document, { key: 'e', shiftKey: true });
    fireEvent.keyDown(document, { key: '+' });
    const pictures = () =>
      ['Canvas', 'Chosen tiles', chosen()[0] ?? ''].map((label) =>
        painted(screen.getByLabelText(label, { selector: 'canvas' })),
      );
    const before = mapChoices();
    expect([pictures(), before[3]]).toEqual([[[5], [], [1]], 'Layer 2']);
    await other.open(TREE);
    other.draw(TREE, 0);
    other.editor.begin(TREE, 0, 0, 'pencil', [1, 1], 1);
    other.editor.commit();
    other.save.changed(other.editor.revision(), TREE);
    await other.save.change((editor) => editor.renameItem(TREE, 'Oak'));
    await vi.waitFor(() => expect(chosen()[0]).toBe('Oak'));
    expect(pictures()).toEqual([[1, 2, 5], [0], [0, 1, 4]]);
    expect(mapChoices()).toEqual(before);
    expect(screen.getAllByRole('option').map(({ textContent }) => textContent)).toEqual(['Hero', 'Oak']);
    fireEvent.click(button('Undo'));
    fireEvent.click(button('Undo'));
    expect([pictures()[0], button('Undo').matches(':disabled')]).toEqual([[1, 5], true]);
  });

  it('REQ-021 shows in the open export dialog, and exports, what the other saved meanwhile', async () => {
    const { painted } = await openTown(TOWN_WITH_MAP);
    await saved();
    const other = await openTab();
    fireEvent.click(card('Village').getByRole('link'));
    await shownCanvas(3);
    chooseMenuItem('Export map…');
    expect(painted(mapPreview())).toEqual([5]);
    await other.open(TREE);
    other.draw(TREE, 0);
    await other.save.change((editor) => editor.renameItem(TREE, 'Oak'));
    await vi.waitFor(() => expect(exportDialog()[2]).toBe('map-tiles-1.png: the tiles of Oak'));
    expect(painted(mapPreview())).toEqual([1, 5]);
    const { names, create } = downloads();
    fireEvent.click(button('Export ZIP'));
    await vi.waitFor(() => expect(names).toEqual(['Town-Village.zip']));
    const { 'map-tiles-1.png': tree } = unzipSync(new Uint8Array(await create.mock.calls[0][0].arrayBuffer()));
    expect(tree).toEqual(other.editor.png(TREE, 0));
  });

  it('chooses the first tile left on the open map after the other cut the chosen image to another size', async () => {
    const town = JSON.parse(TOWN_WITH_MAP);
    town.maps[0].cells[0].rows = [
      [8, 0, 0],
      [0, 0, 0],
    ];
    const other = await townInTwoTabs(JSON.stringify(town));
    fireEvent.click(card('Village').getByRole('link'));
    const canvas = await shownCanvas(3);
    chooseImage('Tree');
    chooseTiles([1, 1]);
    click(canvas, 2, 0);
    fireEvent.click(button('Undo'));
    await other.save.change((editor) => editor.setTileSize(TREE, 3, 1));
    await vi.waitFor(() => expect(chosen()).toEqual(['Hero', `/images/${HERO}`, '1 tile, column 1, row 1']));
    expect(button('Redo')).toHaveProperty('disabled', true);
  });

  it('REQ-004 keeps or drops floating cells, what was copied and the frame together when the other saves', async () => {
    const town = JSON.parse(TOWN_WITH_MAP);
    town.maps[0].cells[0].rows[0][0] = 0;
    town.maps[0].cells[0].rows[1][2] = 0;
    const { painted } = await openTown(JSON.stringify(town));
    await saved();
    const other = await openTab();
    fireEvent.click(card('Village').getByRole('link'));
    const canvas = await shownCanvas(3);
    fireEvent.keyDown(document, { key: 'r' });
    drag(canvas, [1, 0], [1, 1]);
    pressKey('c', { ctrlKey: true });
    drag(canvas, [1, 0], [2, 0]);
    await other.open(TREE);
    other.draw(TREE, 0);
    await vi.waitFor(() => expect(painted(canvas)).toEqual([2]));
    const canPaste = () => !button('Paste').matches(':disabled');
    expect([cellsOf('Selection'), canPaste(), button('Undo').matches(':disabled')]).toEqual([
      [2, 0, 1, 2],
      true,
      false,
    ]);
    await other.save.change((editor) => editor.deleteItem(HERO));
    await vi.waitFor(() => expect(painted(canvas)).toEqual([1]));
    expect([cellsOf('Selection'), button('Undo').matches(':disabled')]).toEqual([null, true]);
    expect(screen.queryByRole('group', { name: 'Selection tools' })).toBeNull();
    pressKey('v', { ctrlKey: true });
    pressKey('ArrowRight');
    expect([painted(canvas), screen.queryByRole('alert')]).toEqual([[1], null]);
  });

  it('stops waiting when the page is left, and shows on the images page what the other saved', async () => {
    const other = await townInTwoTabs();
    await other.open(HERO);
    fireEvent.click(card('Hero').getByRole('link'));
    await screen.findByText(/^This image is open in another tab/);
    manage();
    await screen.findByText('2 images');
    await other.save.change((editor) => editor.addImage('House', 1, 1, new Uint8Array(4)));
    await vi.waitFor(() => expect(cardNames()).toEqual(['Hero', 'Tree', 'House']));
    fireEvent.click(card('Tree').getByRole('link'));
    await shownCanvas(3);
  });

  it('tells on both pages that a drawing was not saved after the other deleted its image, which stays to be downloaded', async () => {
    const other = await townInTwoTabs();
    fireEvent.click(card('Hero').getByRole('link'));
    const canvas = await shownCanvas(2);
    await other.save.change((editor) => editor.deleteItem(HERO));
    click(canvas, 1, 0);
    fireEvent(window, new Event('pagehide'));
    const reason = 'Save failed the saved project no longer has this image';
    await vi.waitFor(() => expect(saveProblem()).toBe(reason));
    manage();
    await screen.findByText('2 images');
    expect([saveProblem(), warnsOnClose()]).toEqual([reason, true]);
    const { create } = downloads();
    const [hero] = await savedImages(create);
    expect(hero.frames[0].cels[0].pixels).toBe('0101');
  });

  it('closes Rename project when another tab replaced the project, and refuses it before the page is told', async () => {
    const other = await townInTwoTabs();
    chooseMenuItem('Rename…');
    await other.save.replace(new core.WasmEditor('Replacement'));
    await vi.waitFor(() => expect([shownProject(), screen.queryByRole('dialog')]).toEqual(['Replacement', null]));
    vi.stubGlobal('BroadcastChannel', undefined);
    const untold = await openTab();
    chooseMenuItem('Rename…');
    fillField('Name', 'StaleName');
    await untold.save.replace(new core.WasmEditor('Another'));
    expect(shownProject()).toBe('Replacement');
    fireEvent.click(openDialog().getByRole('button', { name: 'Rename' }));
    expect((await screen.findByRole('alert')).textContent).toBe('another project was saved in the place of this one');
    expect([shownProject(), screen.queryByRole('dialog')]).toEqual(['Another', null]);
  });

  it.each(['Rename', 'Delete'])(
    'says at %s that the other deleted the image, and shows the images left',
    async (action) => {
      vi.stubGlobal('BroadcastChannel', undefined);
      const { save } = await townInTwoTabs();
      chooseMenuItem(`${action}…`, cardNode('Tree'));
      await screen.findByRole('dialog');
      await save.change((editor) => editor.deleteItem(TREE));
      expect(cardNames()).toEqual(['Hero', 'Tree']);
      fireEvent.click(openDialog().getByRole('button', { name: action }));
      expect((await screen.findByRole('alert')).textContent).toMatch(/image/);
      expect([cardNames(), screen.queryByRole('dialog')]).toEqual([['Hero'], null]);
      await openProject(TOWN_PROJECT);
      expect([cardNames(), screen.queryByRole('dialog')]).toEqual([['Hero', 'Tree'], null]);
    },
  );

  it('goes back to the images and says so when what was saved cannot be read before opening one', async () => {
    await townInTwoTabs();
    const fails = vi.spyOn(indexedDB, 'open').mockImplementation(() => {
      throw new Error('Storage is busy');
    });
    fireEvent.click(card('Hero').getByRole('link'));
    await screen.findByText('The latest saved project could not be brought here. Use Retry before opening this image.');
    expect([location.pathname, saveProblem()]).toEqual(['/', 'Save failed Storage is busy']);
    fails.mockRestore();
    fireEvent.click(button('Retry'));
    await vi.waitFor(() => expect(saveProblem()).toBeUndefined());
    fireEvent.click(card('Hero').getByRole('link'));
    await shownCanvas(2);
  });
});

function pixelsOf(drawn: [x: number, y: number, colors: string][]) {
  const pixels = Array.from({ length: 20 * 10 }, () => '00');
  for (const [x, y, colors] of drawn) pixels.splice(y * 20 + x, colors.length / 2, ...(colors.match(/../g) ?? []));
  return pixels.join('');
}

function tab(name: string | RegExp) {
  return screen.getByRole('tab', { name });
}

function shownPanel() {
  const panel = screen.getByRole('tabpanel');
  const shown = screen.getByRole('tab', { selected: true });
  expect([shown.getAttribute('aria-controls'), panel.getAttribute('aria-labelledby')]).toEqual([panel.id, shown.id]);
  return shown.textContent;
}

function consoleChoice() {
  return screen.getByRole<HTMLSelectElement>('combobox', { name: 'Console' });
}

function chooseConsole(name: string) {
  const { value } = within(consoleChoice()).getByRole<HTMLOptionElement>('option', { name });
  fireEvent.change(consoleChoice(), { target: { value } });
}

function notices() {
  const panel = within(screen.getByRole('group', { name: 'Console check' }));
  return panel.queryAllByText(/tile|color|Nothing/).map((line) => line.textContent.trim());
}

function marks() {
  return document.querySelector('.tile-marks path')?.getAttribute('d') ?? undefined;
}

function placed({ left, top, width, height }: CSSStyleDeclaration) {
  return { left, top, width, height };
}

function pressBlock(canvas: HTMLElement, x: number, y: number) {
  const point = at(x, y, { width: 20, height: 10 });
  fireEvent.pointerDown(canvas, point);
  return () => fireEvent.pointerUp(canvas, point);
}

describe('REQ-022 Console check', () => {
  const blocks = {
    ...TOWN[1],
    name: 'Blocks',
    width: 20,
    height: 10,
    palette: ['#00000000', '#000000FF', '#FFFFFFFF', '#FF0000FF', '#00FF00FF', '#0000FFFF'],
    frames: TOWN[1].frames.map((frame, index) => ({
      ...frame,
      cels: [
        {
          ...frame.cels[0],
          pixels: pixelsOf(
            index
              ? [[0, 0, '01']]
              : [
                  [0, 0, '010203'],
                  [16, 8, '01020304'],
                ],
          ),
        },
        { ...frame.cels[1], pixels: pixelsOf(index ? [] : [[3, 0, '0405']]) },
      ],
    })),
  };
  const town = JSON.parse(TOWN_WITH_MAP);
  const projectWith = (image: object) =>
    JSON.stringify({
      ...town,
      images: [...town.images, JSON.parse(JSON.stringify(image).replaceAll('-0000000', '-9000000'))],
    });
  const BLOCKS = TREE.replace('-0000000', '-9000000');
  const BOTH = 'M0 0h8v8h-8zM16 8h4v2h-4z';

  async function openBlocks(image: object = blocks) {
    await openTown(projectWith(image));
    const check = vi.spyOn(core.WasmEditor.prototype, 'checkConsole');
    visit(BLOCKS);
    const canvas = await shownCanvas(20);
    fireEvent.click(tab('Console check'));
    return { canvas, check };
  }

  it('starts on the layers and shows one of the two panels at a time', async () => {
    await workspace();
    expect(shownPanel()).toBe('Layers');
    expect(screen.queryByRole('combobox', { name: 'Console' })).toBeNull();
    fireEvent.click(tab('Console check'));
    expect(shownPanel()).toBe('Console check');
    expect(screen.queryByRole('group', { name: 'Layers' })).toBeNull();
    expect(consoleChoice().value).toBe('');
  });

  it('moves between the tabs with the keys, without moving floating pixels or keeping shortcuts from the page', async () => {
    await workspace();
    pressKey('a', { ctrlKey: true });
    fireEvent.click(button('Rotate'));
    const position = selectionPosition();
    tab('Layers').focus();
    for (const [key, name] of [
      ['ArrowRight', 'Console check'],
      ['ArrowRight', 'Layers'],
      ['ArrowLeft', 'Console check'],
      ['Home', 'Layers'],
      ['End', 'Console check'],
    ]) {
      expect(pressKey(key)).toBe(false);
      expect([shownPanel(), document.activeElement]).toEqual([name, tab(name)]);
    }
    expect([tab('Layers').tabIndex, tab('Console check').tabIndex]).toEqual([-1, 0]);
    expect(selectionPosition()).toEqual(position);
    pressKey('l');
    expect(button('Line').getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(tab('Layers'), { detail: 1 });
    expect(document.activeElement).toBe(screen.getByRole('region', { name: 'Viewport' }));
  });

  it('keeps the outlines while the layers are shown, and marks the tab while a console is chosen', async () => {
    await openBlocks();
    chooseConsole('NES / Famicom');
    fireEvent.click(tab('Layers'));
    expect([shownPanel(), marks()]).toEqual(['Layers', BOTH]);
    fireEvent.click(tab('Console check, console chosen'));
    chooseConsole('No check');
    expect(shownPanel()).toBe('Console check');
  });

  it('shows what the chosen console could not, with an outline on each tile, until No check is chosen', async () => {
    const { check } = await openBlocks();
    const options = within(consoleChoice()).getAllByRole('option');
    expect(options.map(({ textContent }) => textContent)).toEqual([
      'No check',
      'Game Boy',
      'Game Boy Color',
      'NES / Famicom',
      'SNES / SFC',
    ]);
    expect([notices(), marks(), check.mock.calls.length]).toEqual([[], undefined, 0]);
    chooseConsole('NES / Famicom');
    expect([notices(), marks()]).toEqual([['2 tiles have more than 4 colors', '3 colors not on this console'], BOTH]);
    chooseConsole('Game Boy');
    expect(notices()).toEqual(['2 tiles have more than 4 colors', '5 colors in this frame, 4 at most']);
    chooseConsole('Game Boy Color');
    expect(notices()).toEqual(['2 tiles have more than 4 colors']);
    chooseConsole('SNES / SFC');
    expect([notices(), marks()]).toEqual([['Nothing to point out'], undefined]);
    check.mockClear();
    chooseConsole('No check');
    expect([notices(), marks(), check.mock.calls.length]).toEqual([[], undefined, 0]);
  });

  it('lists each missing color with the nearest one the console has, folded at first', async () => {
    await openBlocks();
    chooseConsole('NES / Famicom');
    const list = screen.getByText('3 colors not on this console').closest('details');
    expect(list?.open).toBe(false);
    const rows = within(list ?? document.body).getAllByRole('listitem', { hidden: true });
    const pairs = rows.map((row) => [
      within(row).getByRole('img', { hidden: true }).getAttribute('aria-label'),
      row.textContent,
    ]);
    expect(pairs).toEqual([
      ['#FF0000FF', expect.stringMatching(/→ *#F76A63$/)],
      ['#00FF00FF', expect.stringMatching(/→ *#4AD211$/)],
      ['#0000FFFF', expect.stringMatching(/→ *#2F1EFF$/)],
    ]);
  });

  it('lists 100 missing colors and tells how many more there are', async () => {
    const hex = Array.from({ length: 102 }, (_, index) => (index + 1).toString(16).padStart(2, '0').toUpperCase());
    const [first, second] = blocks.frames;
    const cels = [{ ...first.cels[0], pixels: pixelsOf([[0, 0, hex.join('')]]) }, second.cels[1]];
    const palette = ['#00000000', ...hex.map((red) => `#${red}0102FF`)];
    await openBlocks({ ...blocks, palette, frames: [{ ...first, cels }, second] });
    chooseConsole('NES / Famicom');
    const list = screen.getByText('102 colors not on this console').closest('details');
    const rows = within(list ?? document.body).getAllByRole('listitem', { hidden: true });
    expect([rows.length, rows[99].textContent, rows[100].textContent]).toEqual([
      101,
      expect.stringMatching(/→ *#[0-9A-F]{6}$/),
      'and 2 more',
    ]);
  });

  it('leaves the space and enter keys to the list, and the keys to the canvas after a click', async () => {
    await openBlocks();
    chooseConsole('NES / Famicom');
    const summary = screen.getByText('3 colors not on this console');
    summary.focus();
    expect(pressKey(' ')).toBe(true);
    pressKey('a', { ctrlKey: true });
    fireEvent.click(button('Rotate'));
    summary.focus();
    expect(pressKey('Enter')).toBe(true);
    expect(screen.getByText('Enter to apply · Esc to cancel')).toBeDefined();
    fireEvent.click(summary, { detail: 1 });
    expect(document.activeElement).toBe(screen.getByRole('region', { name: 'Viewport' }));
  });

  it('changes when a stroke ends, not while it is drawn, and follows undo and redo', async () => {
    const { canvas, check } = await openBlocks();
    chooseConsole('Game Boy Color');
    fireEvent.click(button('Color 1'));
    check.mockClear();
    const release = pressBlock(canvas, 19, 8);
    expect([marks(), check.mock.calls.length]).toEqual([BOTH, 0]);
    release();
    expect([notices(), marks()]).toEqual([['1 tile has more than 4 colors'], 'M0 0h8v8h-8z']);
    fireEvent.click(button('Undo'));
    expect(marks()).toBe(BOTH);
    fireEvent.click(button('Redo'));
    expect([marks(), check.mock.calls.length]).toEqual(['M0 0h8v8h-8z', 3]);
  });

  it('checks the visible layers and the colors as they are changed', async () => {
    await openBlocks();
    chooseConsole('NES / Famicom');
    fireEvent.click(tab('Layers'));
    fireEvent.click(button('Visible — Leaves'));
    fireEvent.click(tab(/^Console check/));
    expect([notices(), marks()]).toEqual([
      ['1 tile has more than 4 colors', '2 colors not on this console'],
      'M16 8h4v2h-4z',
    ]);
    fireEvent.click(button('Color 3'));
    await saveColor('Edit color', { RGB: '#ffffff' });
    expect([notices(), marks()]).toEqual([['1 color not on this console'], undefined]);
  });

  it('follows the frame being edited and takes the outlines off during playback', async () => {
    const { check } = await openBlocks();
    chooseConsole('Game Boy Color');
    fireEvent.click(button('Frame 2'));
    expect([notices(), marks()]).toEqual([['Nothing to point out'], undefined]);
    fireEvent.click(button('Frame 1'));
    expect(marks()).toBe(BOTH);
    check.mockClear();
    const { pass } = animationFrames();
    fireEvent.click(button('Play'));
    pass(0);
    expect(marks()).toBeUndefined();
    pass(60);
    expect([played(), marks(), notices()]).toEqual(['Playing 2 / 2', undefined, ['2 tiles have more than 4 colors']]);
    fireEvent.click(button('Stop'));
    expect([marks(), check.mock.calls.length]).toEqual([BOTH, 0]);
  });

  it('keeps the outlines on the picture and does not check again for a zoom, a tool, a copy or pixels that float', async () => {
    const { canvas, check } = await openBlocks();
    chooseConsole('Game Boy Color');
    check.mockClear();
    pressKey('+');
    const outlines = document.querySelector<SVGElement>('.tile-marks');
    expect(outlines?.getAttribute('viewBox')).toBe('0 0 20 10');
    expect(outlines && placed(outlines.style)).toEqual(placed(canvas.style));
    fireEvent.click(button('Select'));
    pressKey('a', { ctrlKey: true });
    fireEvent.click(button('Copy'));
    fireEvent.click(button('Paste'));
    expect(screen.getByText('Enter to apply · Esc to cancel')).toBeDefined();
    expect([marks(), check.mock.calls.length]).toEqual([BOTH, 0]);
  });

  it('keeps the console on the way to the other pages, not on a map, and forgets it with the page', async () => {
    await openBlocks();
    chooseConsole('NES / Famicom');
    visit(TREE);
    await shownCanvas(3);
    expect(shownPanel()).toBe('Layers');
    fireEvent.click(tab(/^Console check/));
    expect([consoleChoice().value, notices()]).toEqual(['nes', ['1 color not on this console']]);
    manage();
    fireEvent.click(card('Village').getByRole('link'));
    await screen.findByLabelText('Canvas');
    expect(screen.queryByRole('tab')).toBeNull();
    expect(screen.getByRole('group', { name: 'Layers' })).toBeDefined();
    manage();
    visit(BLOCKS);
    await shownCanvas(20);
    fireEvent.click(tab(/^Console check/));
    expect([consoleChoice().value, marks()]).toEqual(['nes', BOTH]);
    await saved();
    cleanup();
    render(<Page />);
    await shownCanvas(20);
    fireEvent.click(tab('Console check'));
    expect([consoleChoice().value, notices(), marks()]).toEqual(['', [], undefined]);
  });
});

function outsideEdits() {
  const { call } = agent();
  const starts = vi.spyOn(Autosave.prototype, 'start');
  const project = () => call('get_project').answer;
  async function edit(tool: string, args: object, next = () => {}) {
    const { revision } = project();
    const answering = act(() => {
      const [save] = starts.mock.contexts.slice(-1);
      if (!(save instanceof Autosave)) throw new Error('The page saves its project');
      const answer = save.edit(tool, JSON.stringify({ ...args, expected_revision: revision }));
      next();
      return answer;
    });
    const [isError, text] = await answering;
    return isError ? JSON.parse(text).error : 'done';
  }
  const batch = (operations: object[], next?: () => void) => edit('apply_operations', { operations }, next);
  return { edit, batch, project };
}

function chosenLayer() {
  return layerButtons().find(({ ariaPressed }) => ariaPressed === 'true')?.textContent;
}

async function downloadedTree() {
  const { create } = downloads();
  manage();
  return (await savedImages(create))[1];
}

function deleteColor(index: number) {
  return { op: 'delete_color', image: TREE, index };
}

function addRange(name: string) {
  return { op: 'set_range', name, from: TREE_FRAME, to: TREE_FRAME };
}

describe('REQ-014 and REQ-028 an edit from outside', () => {
  const [TRUNK, LEAVES] = TOWN[1].layers.map(({ id }) => id);
  const [GROUND] = VILLAGE.layers.map(({ id }: { id: string }) => id);
  const SKY = GROUND.replace(/31$/, '32');
  const CORNER = { frame: TREE_FRAME, layer: TRUNK, x: 2, y: 1, rows: ['02'] };

  it('is painted and saved at once, and undone here like an edit made here', async () => {
    const { edit } = outsideEdits();
    const { canvas, painted } = await openTree();
    await saved();
    expect(await edit('set_pixels', CORNER)).toBe('done');
    expect([painted(canvas), painted(frameThumbnail(1)), warnsOnClose()]).toEqual([[1, 5], [1, 5], true]);
    fireEvent.click(button('Undo'));
    expect(painted(canvas)).toEqual([1]);
    expect(await edit('redo', {})).toBe('done');
    expect(painted(canvas)).toEqual([1, 5]);
    await saved();
    cleanup();
    render(<Page />);
    expect(painted(await shownCanvas(3))).toEqual([1, 5]);
  });

  it('keeps the chosen layer when layers move, for a press that follows at once', async () => {
    const { edit } = outsideEdits();
    const { canvas } = await openTree();
    fireEvent.click(button('Leaves'));
    await edit('update_layer', { layer: LEAVES, change: { position: 0 } }, () => click(canvas, 0, 0));
    expect([layerOrder(), chosenLayer()]).toEqual([['Trunk', 'Leaves'], 'Leaves']);
    const [{ cels }] = (await downloadedTree()).frames;
    expect(cels.map(({ pixels }: { pixels: string }) => pixels)).toEqual(['010000000000', '000200000000']);
  });

  it('chooses the layer left below when one call deletes the chosen layer and others', async () => {
    const { batch } = outsideEdits();
    await openTree();
    fireEvent.click(button('Leaves'));
    const added = ['51', '52', '53'].map((end) => TRUNK.replace(/..$/, end));
    expect(await batch(added.map((id) => ({ op: 'add_layer', above: TRUNK, id })))).toBe('done');
    expect(chosenLayer()).toBe('Leaves');
    expect(await batch([LEAVES, ...added].map((layer) => ({ op: 'delete_layer', layer })))).toBe('done');
    expect([layerOrder(), chosenLayer()]).toEqual([['Trunk'], 'Trunk']);
  });

  it('keeps the chosen frame when frames move, and goes to the one before when it is deleted', async () => {
    const { edit, batch } = outsideEdits();
    const { canvas, painted } = await openTree();
    fireEvent.click(button('Frame 2'));
    expect(await edit('update_frame', { frame: TREE_LAST_FRAME, change: { position: 0 } })).toBe('done');
    expect([selectedFrame(), painted(canvas)]).toEqual(['1', [5]]);
    expect(await edit('update_frame', { frame: TREE_LAST_FRAME, change: { position: 1 } })).toBe('done');
    expect([selectedFrame(), painted(canvas)]).toEqual(['2', [5]]);
    expect(
      await batch([
        { op: 'delete_range', image: TREE, name: 'same' },
        { op: 'delete_frame', frame: TREE_LAST_FRAME },
      ]),
    ).toBe('done');
    expect([selectedFrame(), painted(canvas), listedTimes()]).toEqual(['1', [1], [50]]);
  });

  it('keeps the chosen color when the colors before it are deleted, and one of the palette when it is gone', async () => {
    const { edit, batch } = outsideEdits();
    await openTree();
    for (let count = 0; count < 2; count++) await saveColor('Add color', { RGB: '#010203' });
    expect(currentColor()).toBe('4#010203FF');
    expect(await batch([deleteColor(3), deleteColor(1)])).toBe('done');
    expect(currentColor()).toBe('2#010203FF');
    expect(await edit('undo', { steps: 2 })).toBe('done');
    expect(currentColor()).toBe('4#010203FF');
    expect(await batch([deleteColor(4), deleteColor(3)])).toBe('done');
    expect(currentColor()).toBe('2#778899FF');
  });

  it('keeps the chosen range by its name', async () => {
    const { batch } = outsideEdits();
    await openTree();
    fireEvent.change(rangeSelect(), { target: { value: 'same' } });
    expect(await batch([addRange('walk'), addRange('run')])).toBe('done');
    expect(chosenBands()).toEqual(['same · 2']);
    expect(await batch([{ op: 'delete_range', image: TREE, name: 'same' }])).toBe('done');
    expect([chosenBands(), rangeSelect().value]).toEqual([[], '']);
  });

  it('closes the open dialog of the chosen color when that color is deleted, though others follow it', async () => {
    const { edit, batch } = outsideEdits();
    await openTree();
    for (const RGB of ['#010203', '#040506', '#070809']) await saveColor('Add color', { RGB });
    fireEvent.click(button('Color 3'));
    openColor('Edit color');
    expect(await batch([deleteColor(3), deleteColor(1)])).toBe('done');
    expect([screen.queryByRole('dialog'), currentColor()]).toEqual([null, '2#040506FF']);
    fireEvent.click(button('Color 3'));
    openColor('Edit color');
    expect(await edit('undo', { steps: 3 })).toBe('done');
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('keeps the open dialog on its color when colors around it are deleted', async () => {
    const { batch } = outsideEdits();
    await openTree();
    for (const RGB of ['#010203', '#040506', '#070809']) await saveColor('Add color', { RGB });
    fireEvent.click(button('Color 4'));
    const dialog = openColor('Edit color', { RGB: '#0A0B0C' });
    expect(await batch([deleteColor(5), deleteColor(3), deleteColor(1)])).toBe('done');
    expect(dialog.values()[0]).toBe('#0a0b0c');
    dialog.save();
    await dialogClosed();
    expect(currentColor()).toBe('2#0A0B0CFF');
  });

  it('chooses no range and closes its open dialog when it is deleted and another is added at once', async () => {
    const { batch } = outsideEdits();
    await openTree();
    fireEvent.change(rangeSelect(), { target: { value: 'same' } });
    chooseMenuItem('Edit range…');
    expect(await batch([addRange('walk')])).toBe('done');
    expect(rangeFields()[0]).toBe('same');
    const deletion = { op: 'delete_range', image: TREE, name: 'same' };
    expect(await batch([deletion, addRange('run')])).toBe('done');
    expect([screen.queryByRole('dialog'), bandTitles().toSorted(), chosenBands(), rangeSelect().value]).toEqual([
      null,
      ['run · 1', 'walk · 1'],
      [],
      '',
    ]);
  });

  it('leaves the chosen range to follow its name when it is renamed, undone and redone here', async () => {
    const { batch } = outsideEdits();
    await openTree();
    expect(await batch([addRange('walk')])).toBe('done');
    fireEvent.change(rangeSelect(), { target: { value: 'same' } });
    chooseMenuItem('Edit range…');
    fillField('Name', 'run');
    fireEvent.click(button('Save changes'));
    await dialogClosed();
    const chosenAfter = (step: string) => {
      fireEvent.click(button(step));
      return rangeSelect().value;
    };
    expect([rangeSelect().value, chosenAfter('Undo'), chosenAfter('Redo')]).toEqual(['run', 'same', 'run']);
  });

  it('goes on playing when it succeeds without a change, which leaves the history and what is saved', async () => {
    const { edit, project } = outsideEdits();
    const { canvas } = await openTree();
    click(canvas, 0, 0);
    click(canvas, 0, 1);
    fireEvent.click(button('Undo'));
    await saved();
    const { pass, waiting } = animationFrames();
    fireEvent.click(button('Play'));
    pass(0);
    pass(50);
    const before = project();
    expect(await edit('set_pixels', { ...CORNER, x: 1, y: 0 })).toBe('done');
    expect([played(), waiting.size, project(), warnsOnClose()]).toEqual(['Playing 2 / 2', 1, before, false]);
    fireEvent.click(button('Stop'));
    expect(['Undo', 'Redo'].map((step) => button(step).matches(':disabled'))).toEqual([false, false]);
  });

  it('stops playback, and then shows the frame being edited', async () => {
    const { edit } = outsideEdits();
    const { canvas, painted } = await openTree();
    const { pass, waiting } = animationFrames();
    fireEvent.click(button('Play'));
    pass(0);
    pass(50);
    expect([played(), painted(canvas)]).toEqual(['Playing 2 / 2', [5]]);
    expect(await edit('set_pixels', { ...CORNER, x: 0 })).toBe('done');
    expect([played(), waiting.size, painted(canvas)]).toEqual([undefined, 0, [1, 3]]);
  });

  it('is refused during playback without stopping it when it changes nothing', async () => {
    const { edit } = outsideEdits();
    await openTree();
    const { pass } = animationFrames();
    fireEvent.click(button('Play'));
    pass(0);
    expect(await edit('undo', {})).toBe('HistoryEmpty');
    expect(played()).toBe('Playing 1 / 2');
  });

  it('is refused during a stroke and while pixels float, which stay as they are', async () => {
    const { edit, project } = outsideEdits();
    const { canvas, painted } = await openTree();
    const { revision } = project();
    fireEvent.pointerDown(canvas, at(0, 0));
    expect([await edit('set_pixels', CORNER), await edit('undo', {})]).toEqual(['PreviewActive', 'PreviewActive']);
    expect([painted(canvas), project().revision]).toEqual([[0, 1], revision]);
    fireEvent.pointerUp(canvas, at(0, 0));
    pressKey('a', { ctrlKey: true });
    fireEvent.click(button('Flip vertical'));
    const floating = () => [painted(canvas), selectionPosition(), chosenLayer(), project().revision];
    const before = floating();
    expect([await edit('set_pixels', CORNER), await edit('undo', {})]).toEqual(['PreviewActive', 'PreviewActive']);
    expect(floating()).toEqual(before);
    pressKey('Escape');
    expect(painted(canvas)).toEqual([0, 1]);
    expect(await edit('undo', {})).toBe('done');
    expect(painted(canvas)).toEqual([1]);
  });

  it('REQ-022 checks the frame again against the chosen console', async () => {
    const { edit } = outsideEdits();
    await openTree();
    fireEvent.click(tab('Console check'));
    chooseConsole('NES / Famicom');
    const before = notices();
    expect(await edit('add_color', { image: TREE, rgba: '#FF0000FF' })).toBe('done');
    expect(await edit('set_pixels', { ...CORNER, rows: ['03'] })).toBe('done');
    expect(notices()).not.toEqual(before);
  });

  it('never gives the duration in an open dialog to another frame', async () => {
    const { edit } = outsideEdits();
    await openTree();
    fireEvent.click(button('Frame 2'));
    openDurationEdit();
    expect(await edit('update_frame', { frame: TREE_LAST_FRAME, change: { position: 0 } })).toBe('done');
    expect(durationTargets().shown().at(-1)).toBe('1 · 70 ms');
    screen.getByLabelText<HTMLInputElement>('Duration (ms)').valueAsNumber = 90;
    fireEvent.click(button('Save changes'));
    await dialogClosed();
    expect(listedTimes()).toEqual([90, 50]);
  });

  it('REQ-020 is painted on the open map, whose chosen layer it keeps', async () => {
    const { edit, batch } = outsideEdits();
    const { canvas, painted } = await openVillage();
    const { create } = downloads();
    const before = painted(canvas);
    expect(await edit('add_layer', { above: GROUND, name: 'Sky', id: SKY })).toBe('done');
    expect([layerOrder(), chosenLayer()]).toEqual([['Sky', 'Ground'], 'Ground']);
    fireEvent.click(button('Sky'));
    chooseImage('Tree');
    chooseTiles([1, 0]);
    await edit('update_layer', { layer: SKY, change: { position: 0 } }, () => click(canvas, 2, 0));
    expect([layerOrder(), chosenLayer()]).toEqual([['Ground', 'Sky'], 'Sky']);
    expect(painted(canvas)).toEqual([...new Set([...[before].flat(), 2])].toSorted());
    expect(await batch([{ op: 'delete_layer', layer: SKY }])).toBe('done');
    expect([layerOrder(), chosenLayer(), painted(canvas)]).toEqual([['Ground'], 'Ground', before]);
    fireEvent.click(button('Undo'));
    expect(await placedRows(create)).toEqual([
      [
        [0, 0, 2],
        [0, 0, 0],
      ],
      [
        [8, 1, 0],
        [0, 6, 7],
      ],
    ]);
  });

  it('REQ-033 changes the list on the page of images, under an open dialog', async () => {
    const { edit } = outsideEdits();
    await openTown();
    chooseMenuItem('Rename…', cardNode('Tree'));
    expect(await edit('rename_image', { image: HERO, name: 'Knight' })).toBe('done');
    expect(await edit('rename_project', { name: 'City' })).toBe('done');
    expect(await edit('set_pixels', CORNER)).toBe('NotOpenInPage');
    expect([shownProject(), cardNames()]).toEqual(['City', ['Knight', 'Tree']]);
    fillField('Name', 'Oak');
    await confirm('Rename');
    expect(cardNames()).toEqual(['Knight', 'Oak']);
    await saved();
  });
});
