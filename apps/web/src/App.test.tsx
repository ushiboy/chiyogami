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

function selectionPosition() {
  const { left, top } = screen.getByLabelText('Selection').style;
  return [left, top];
}

function layerOrder() {
  return screen.getAllByRole('button', { name: /^Layer \d/ }).map((entry) => entry.textContent);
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
  fireEvent.click(button('Move down'));
  fireEvent.click(button('Delete layer'));
  selected('Layer 1');
  fireEvent.click(button('Delete layer'));
  selected('Layer 2');
  fireEvent.click(button('Delete layer'));
  expect(screen.getByRole('alert').textContent).toMatch(/last layer/);
  selected('Layer 2');
  fireEvent.click(button('Undo'));
  fireEvent.click(button('Layer 1'));
  fireEvent.click(button('Redo'));
  selected('Layer 2');
});

it('REQ-010 and REQ-009 rename only on confirmation outside IME composition and keep shortcuts out of the field', async () => {
  await workspace();
  const name = screen.getByRole('textbox', { name: 'Layer name' });
  name.focus();
  fireEvent.change(name, { target: { value: '空' } });
  fireEvent.compositionStart(name);
  fireEvent.keyDown(name, { key: 'Enter' });
  fireEvent.compositionEnd(name);
  fireEvent.keyDown(name, { key: 'Enter', isComposing: true });
  expect(button('Layer 1')).toBeDefined();
  fireEvent.keyDown(name, { key: 'l' });
  expect(button('Pencil').getAttribute('aria-pressed')).toBe('true');
  fireEvent.keyDown(name, { key: 'Enter' });
  expect(button('空').getAttribute('aria-pressed')).toBe('true');
  fireEvent.change(screen.getByRole('textbox', { name: 'Layer name' }), { target: { value: '  ' } });
  fireEvent.click(button('Rename'));
  expect(screen.getByRole('alert').textContent).toMatch(/non-whitespace/);
  expect(button('空').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Undo'));
  expect(button('Layer 1')).toBeDefined();
});

it('REQ-010 reports locked drawing and deletion without adding a history entry', async () => {
  const { canvas } = await workspace();
  fireEvent.click(button('Add layer'));
  fireEvent.click(button('Locked — Layer 2'));
  fireEvent.pointerDown(canvas, { pointerId: 2, clientX: 15, clientY: 25, button: 0 });
  expect(screen.getByRole('alert').textContent).toMatch(/locked/);
  fireEvent.click(button('Delete layer'));
  expect(screen.getByRole('alert').textContent).toMatch(/locked/);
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
  const rgb = screen.getByLabelText('RGB');
  fireEvent.input(rgb, { target: { value: '#ff0000' } });
  fireEvent.input(rgb, { target: { value: '#abcdef' } });
  fireEvent.input(screen.getByLabelText('Alpha'), { target: { value: '128' } });
  fireEvent.click(button('Apply color'));
  const pixels = new Uint8ClampedArray(4096);
  pixels.set([171, 205, 239, 128]);
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: pixels }), 0, 0);
  fireEvent.click(button('Undo'));
  pixels.set([24, 24, 24, 255]);
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: pixels }), 0, 0);
  expect(screen.getByLabelText('RGB')).toHaveProperty('value', '#181818');
  fireEvent.click(button('Redo'));
  expect(screen.getByLabelText('Alpha')).toHaveProperty('value', '128');
  fireEvent.click(button('Color 0'));
  expect(button('Apply color')).toHaveProperty('disabled', true);
  expect(screen.getByText(/transparent.*fixed/i)).toBeDefined();
});

it('REQ-031 selects an appended color and keeps a usable color when undo removes it', async () => {
  const { canvas, draw } = await workspace();
  fireEvent.click(button('Color 0'));
  fireEvent.input(screen.getByLabelText('RGB'), { target: { value: '#010203' } });
  fireEvent.input(screen.getByLabelText('Alpha'), { target: { value: '254' } });
  fireEvent.click(button('Add color'));
  expect(button('Color 16').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Undo'));
  expect(screen.queryByRole('button', { name: 'Color 16' })).toBeNull();
  expect(button('Color 15').getAttribute('aria-pressed')).toBe('true');
  fireEvent.click(button('Redo'));
  fireEvent.click(button('Color 16'));
  fireEvent.pointerDown(canvas, { pointerId: 1, clientX: 15, clientY: 25, button: 0 });
  expect(draw).toHaveBeenLastCalledWith(expect.objectContaining({ data: new Uint8ClampedArray([1, 2, 3, 254]) }), 0, 0);
});

it('REQ-010 and REQ-031 disable layer and palette controls until the stroke ends', async () => {
  const { canvas } = await workspace();
  fireEvent.pointerDown(canvas, { pointerId: 2, clientX: 15, clientY: 25, button: 0 });
  const controls = [
    button('Color 2'),
    button('Add color'),
    button('Add layer'),
    button('Locked — Layer 1'),
    screen.getByLabelText('Layer name'),
    screen.getByLabelText('Alpha'),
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

it('REQ-031 keeps the selected color and history on invalid alpha input', async () => {
  await workspace();
  fireEvent.click(button('Color 3'));
  fireEvent.input(screen.getByLabelText('Alpha'), { target: { value: '256' } });
  fireEvent.click(button('Add color'));
  expect(screen.getByRole('alert').textContent).toMatch(/alpha.*integer in range/i);
  expect(button('Undo')).toHaveProperty('disabled', true);
  expect(button('Color 3').getAttribute('aria-pressed')).toBe('true');
  expect(screen.queryByRole('button', { name: 'Color 16' })).toBeNull();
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
  fireEvent.click(button('Add color'));
  expect(palette.scrollTop).toBe(60);
  fireEvent.click(button('Add layer'));
  layers.scrollTop = 90;
  fireEvent.click(button('Layer 1'));
  expect(layers.scrollTop).toBe(50);
  expect(palette.scrollTop).toBe(60);
  expect([document.documentElement, frame, canvas].map((node) => node.scrollTop)).toEqual([0, 0, 0]);
});

it('REQ-010 keeps focus after Enter renames a layer and follows undo and redo in the same field', async () => {
  await workspace();
  const field = screen.getByLabelText('Layer name');
  field.focus();
  fireEvent.change(field, { target: { value: 'Sky' } });
  fireEvent.keyDown(field, { key: 'Enter' });
  expect(button('Sky')).toBeDefined();
  expect(document.activeElement).toBe(field);
  fireEvent.click(button('Undo'));
  expect(field).toHaveProperty('value', 'Layer 1');
  fireEvent.click(button('Redo'));
  expect(field).toHaveProperty('value', 'Sky');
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
  fireEvent.keyDown(document, { key: '1' });
  expect(box.style.width).toBe('3px');
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  expect(box.style.height).toBe('32px');
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(screen.queryByLabelText('Selection')).toBeNull();
  expect(button('Undo')).toHaveProperty('disabled', true);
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

it('REQ-004 commits before switching tools or layers and blocks the next action on a failed commit', async () => {
  const { canvas } = await workspace();
  const point = { pointerId: 1, button: 0, clientX: 15, clientY: 25 };
  fireEvent.pointerDown(canvas, point);
  fireEvent.pointerUp(canvas, point);
  fireEvent.click(button('Add layer'));
  fireEvent.click(button('Layer 1'));
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Flip horizontal'));
  const commit = vi.spyOn(core.WasmEditor.prototype, 'commit').mockImplementationOnce(() => {
    throw new Error('Commit rejected');
  });
  fireEvent.click(button('Layer 2'));
  expect(screen.getByRole('alert').textContent).toContain('Commit rejected');
  expect(button('Layer 1').getAttribute('aria-pressed')).toBe('true');
  expect(screen.getByLabelText('Selection')).toBeDefined();
  fireEvent.click(button('Layer 2'));
  expect(screen.queryByLabelText('Selection')).toBeNull();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Rotate'));
  fireEvent.keyDown(document, { key: 'n' });
  expect(commit).toHaveBeenCalledTimes(3);
  expect(button('Pencil').getAttribute('aria-pressed')).toBe('true');
  expect(screen.queryByLabelText('Selection')).toBeNull();
});

it('REQ-004 keeps native editing, page copy and IME shortcuts out of region actions', async () => {
  const { canvas } = await workspace();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  const name = screen.getByLabelText('Layer name');
  name.focus();
  for (const key of ['a', 'c', 'v', 'x', 'Delete'])
    expect(fireEvent.keyDown(name, { key, ctrlKey: key !== 'Delete' })).toBe(true);
  name.blur();
  const selection = document.getSelection();
  selection?.selectAllChildren(button('Copy'));
  expect(fireEvent.keyDown(document, { key: 'c', ctrlKey: true })).toBe(true);
  selection?.removeAllRanges();
  fireEvent.compositionStart(name);
  expect(fireEvent.keyDown(document, { key: 'c', ctrlKey: true })).toBe(true);
  fireEvent.compositionEnd(name);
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

it('REQ-004 leaves Enter to the focused button while a selection floats', async () => {
  await workspace();
  fireEvent.keyDown(document, { key: 'a', ctrlKey: true });
  fireEvent.click(button('Rotate'));
  const rotate = button('Rotate');
  rotate.focus();
  expect(fireEvent.keyDown(rotate, { key: 'Enter' })).toBe(true);
  expect(screen.getByLabelText('Selection')).toBeDefined();
  rotate.blur();
  expect(fireEvent.keyDown(document, { key: 'Enter' })).toBe(false);
  expect(screen.queryByLabelText('Selection')).toBeNull();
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
