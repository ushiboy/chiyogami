// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { App } from './App';
import * as core from './editor/core';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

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

  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
    Object.assign(Object.create(null), { putImageData }),
  );
  return putImageData;
}

function button(name: string) {
  return screen.getByRole('button', { name });
}

describe('App', () => {
  it('offers the connection to chiyogami-mcp only once the wasm core is ready', async () => {
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    render(<App />);

    expect(screen.queryByRole('textbox', { name: 'Connection code' })).toBeNull();
    expect(await screen.findByRole('textbox', { name: 'Connection code' })).toBeDefined();
  });
});
it('REQ-008 opens a 32 by 32 canvas and releases the StrictMode session exactly once', async () => {
  const draw = canvasApi();
  const free = vi.spyOn(core.WasmEditor.prototype, 'free');
  const app = render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
  const canvas = await screen.findByLabelText('Canvas');
  expect(canvas.getAttribute('width')).toBe('32');
  expect(canvas.getAttribute('height')).toBe('32');
  expect(draw).toHaveBeenCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4096), width: 32 }), 0, 0);
  expect(free).not.toHaveBeenCalled();
  app.unmount();
  expect(free).toHaveBeenCalledTimes(1);
});
async function workspace() {
  const draw = canvasApi();
  render(<App />);
  const canvas = await screen.findByLabelText('Canvas');
  vi.spyOn(canvas, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 20, 320, 320));
  Object.assign(canvas, { setPointerCapture: vi.fn(), hasPointerCapture: () => true, releasePointerCapture: vi.fn() });
  return { canvas, draw };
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

it('REQ-008 does not construct an editor when initialisation finishes after unmount', async () => {
  const constructor = vi.spyOn(core, 'WasmEditor');
  const app = render(<App />);
  app.unmount();
  await core.loadCore();
  expect(constructor).not.toHaveBeenCalled();
});

it('REQ-008 displays Canvas errors while keeping the bridge available', async () => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  render(<App />);
  expect((await screen.findByRole('alert')).textContent).toContain('Canvas rendering is unavailable');
  expect(screen.getByRole('textbox', { name: 'Connection code' })).toBeDefined();
});
it('REQ-008 unregisters preview_cel on unmount', async () => {
  canvasApi();
  const registerTool = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(document, 'modelContext', { configurable: true, value: { registerTool } });
  try {
    const app = render(<App />);
    await screen.findByLabelText('Canvas');
    expect(registerTool).toHaveBeenCalledOnce();
    const [tool, options] = registerTool.mock.calls[0];
    expect(tool.name).toBe('preview_cel');
    expect(options.signal.aborted).toBe(false);
    app.unmount();
    expect(options.signal.aborted).toBe(true);
  } finally {
    Reflect.deleteProperty(document, 'modelContext');
  }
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

it('REQ-008 lets Undo cancel the first stroke before any history exists', async () => {
  const { canvas, draw } = await workspace();
  const start = { pointerId: 1, clientX: 15, clientY: 25, button: 0 };
  fireEvent.pointerDown(canvas, start);
  expect(button('Undo').hasAttribute('disabled')).toBe(false);
  fireEvent.click(button('Undo'));
  fireEvent.pointerUp(canvas, start);
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray(4) }), 0, 0);
  expect(button('Undo').hasAttribute('disabled')).toBe(true);
});
