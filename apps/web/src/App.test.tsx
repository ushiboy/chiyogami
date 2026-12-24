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

async function viewport() {
  const { canvas, draw } = await workspace();
  const frame = screen.getByRole('region', { name: 'Viewport' });
  const box = new DOMRect(40.25, 60.5, 640, 576);
  vi.spyOn(frame, 'getBoundingClientRect').mockImplementation(() => box);
  vi.spyOn(canvas, 'getBoundingClientRect').mockImplementation(() => {
    const width = parseFloat(canvas.style.width);
    return new DOMRect(
      box.left + (box.width - width) / 2 + parseFloat(canvas.style.left),
      box.top + (box.height - width) / 2 + parseFloat(canvas.style.top),
      width,
      width,
    );
  });
  return { canvas, draw, frame, box };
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
  expect(frame.querySelector('.grid')).not.toBeNull();
  fireEvent.keyDown(document, { key: '-' });
  expect(zoom.textContent).toBe('24×');
  fireEvent.keyDown(document, { key: '1' });
  expect(zoom.textContent).toBe('1×');
  expect(screen.getByLabelText('Pixel').textContent).toBe('16, 16');
  expect(frame.querySelector('.grid')).toBeNull();
  expect(canvas.getAttribute('width')).toBe('32');
  expect(draw).toHaveBeenCalledTimes(1);
});

it('REQ-009 bounds Space panning and releases Space on window blur', async () => {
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
    expect(button(name).textContent).toContain((shiftKey ? 'Shift+' : '') + key.toUpperCase());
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
  const input = screen.getByRole('textbox', { name: 'Connection code' });
  const point = { pointerId: 2, button: 1, clientX: 200, clientY: 300 };
  function checkPanBlocked() {
    fireEvent.pointerDown(canvas, point);
    fireEvent.pointerUp(canvas, { ...point, clientX: 240 });
    expect(canvas.style.left).toBe('0px');
  }
  input.focus();
  expect(fireEvent.keyDown(input, { key: 'l' })).toBe(true);
  expect(fireEvent.keyDown(input, { key: 'z', ctrlKey: true })).toBe(true);
  fireEvent.wheel(canvas, { ctrlKey: true, deltaY: -1 });
  expect(screen.getByLabelText('Zoom').textContent).toBe('16×');
  checkPanBlocked();
  input.blur();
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
  fireEvent.resize(window);
  expect(canvas.getBoundingClientRect().left).toBeLessThan(frame.getBoundingClientRect().right);
});

it.each(['Line', 'Color 2'])('REQ-009 pans without painting after a pointer click on %s', async (name) => {
  const { canvas, draw } = await viewport();
  const control = button(name);
  if (name === 'Line') control.focus();
  else screen.getByRole('textbox', { name: 'Connection code' }).focus();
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
