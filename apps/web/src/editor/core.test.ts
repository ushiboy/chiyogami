import { expect, it, onTestFinished } from 'vitest';

import { WasmEditor, snapshot, loadCore } from './core';

const PALETTE = new Uint8Array([0, 0, 0, 0, 0x33, 0x44, 0x55, 0xff]);

function sizeInHeader(png: Uint8Array): [number, number] {
  const header = new DataView(png.buffer, png.byteOffset, png.byteLength);
  return [header.getUint32(16), header.getUint32(20)];
}

function releasing(editor: WasmEditor) {
  onTestFinished(() => editor.free());
  return editor;
}

it('REQ-008 paints one pixel through the Wasm editor', () => {
  const editor = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  editor.begin(0, 0, 'pencil', 1, 0, 1);
  editor.commit();
  expect(editor.rgba(0, 0, 0, 2, 1)).toEqual(new Uint8Array([0, 0, 0, 0, 51, 68, 85, 255]));
});

it('REQ-008 refuses invalid numbers before conversion to unsigned coordinates or colors', () => {
  const editor = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  for (const bad of [-1, Number.NaN, Infinity, -Infinity, 0.5, 2 ** 32, 2 ** 32 + 1]) {
    expect(() => editor.begin(0, 0, 'pencil', bad, 0, 1)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    expect(() => editor.rgba(0, 0, bad, 1, 1)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    expect(() => new WasmEditor('Test', bad, 1, PALETTE)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    expect(() => editor.begin(0, 0, 'pencil', 0, 0, bad)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  }
  expect(() => editor.begin(0, 0, 'pencil', 0, 0, 256)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  expect(() => editor.begin(0, 0, 'pencil', 2, 0, 1)).toThrow(expect.objectContaining({ name: 'OutsideImage' }));
  expect(editor.rgba(0, 0, 0, 2, 1)).toEqual(new Uint8Array(8));
});

it('REQ-008 transfers only changed pixels during a stroke and reports history availability', () => {
  const editor = releasing(new WasmEditor('Test', 4, 2, PALETTE));
  editor.begin(0, 0, 'pencil', 0, 0, 1);
  expect([...editor.takeDirty()]).toEqual([0, 0, 1, 1]);
  editor.drag(3, 0);
  expect([...editor.takeDirty()]).toEqual([1, 0, 3, 1]);
  expect(editor.revision()).toBe(0n);
  editor.cancel();
  expect([...editor.takeDirty()]).toEqual([0, 0, 4, 1]);
  expect(editor.canUndo()).toBe(false);
  editor.begin(0, 0, 'pencil', 0, 0, 1);
  editor.commit();
  expect(editor.revision()).toBe(1n);
  editor.undo();
  expect(editor.canRedo()).toBe(true);
  editor.redo();
  expect(editor.revision()).toBe(3n);
});

it('REQ-008 keeps JS-owned RGBA across real Wasm memory growth', async () => {
  const { memory } = await loadCore();
  const editor = releasing(new WasmEditor('Test', 1, 1, PALETTE));
  editor.begin(0, 0, 'pencil', 0, 0, 1);
  const rgba = editor.rgba(0, 0, 0, 1, 1);
  const size = memory.buffer.byteLength;
  memory.grow(1);
  expect(memory.buffer.byteLength).toBeGreaterThan(size);
  expect([...rgba]).toEqual([51, 68, 85, 255]);
  for (const bad of [NaN, Infinity, 0.1, 2 ** 32, -(2 ** 31) - 1]) {
    expect(() => editor.drag(bad, 0)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  }
});

it('REQ-008 uses the selected drawing tool including erase and fill through Wasm', () => {
  const editor = releasing(new WasmEditor('Test', 3, 3, PALETTE));
  for (const [tool, expected] of [
    ['rectangle', [1, 1, 1, 1, 0, 1, 1, 1, 1]],
    ['fill', [1, 1, 1, 1, 1, 1, 1, 1, 1]],
    ['eraser', [0, 1, 1, 1, 0, 1, 1, 1, 0]],
    ['line', [1, 1, 1, 1, 1, 1, 1, 1, 1]],
  ] as const) {
    const start = tool === 'fill' ? 1 : 0;
    editor.begin(0, 0, tool, start, start, 1);
    if (tool !== 'fill') editor.drag(2, 2);
    editor.commit();
    expect([...editor.rgba(0, 0, 0, 3, 3)]).toEqual(
      expected.flatMap((color) => (color ? [51, 68, 85, 255] : [0, 0, 0, 0])),
    );
  }
});

it('REQ-008 rejects untyped palette arrays before Wasm can truncate their components', () => {
  expect(() => Reflect.construct(WasmEditor, ['Test', 1, 1, [0, 0, 0, 0, 256, -1, 1.2, 255]])).toThrow(
    expect.objectContaining({ name: 'InvalidPalette' }),
  );
});

it.each([
  ['a stray byte', new Uint8Array([0, 0, 0, 0, 0x33])],
  ['no entry', new Uint8Array()],
])('REQ-001 refuses a palette with %s', (_, palette) => {
  expect(() => new WasmEditor('Test', 1, 1, palette)).toThrow(expect.objectContaining({ name: 'InvalidPalette' }));
});

it('REQ-008 keeps only unpainted segments dirty when committing a long stroke', () => {
  const editor = releasing(new WasmEditor('Test', 32, 32, PALETTE));
  editor.begin(0, 0, 'pencil', 0, 0, 1);
  editor.drag(31, 31);
  expect([...editor.takeDirty()]).toEqual([0, 0, 32, 32]);
  editor.drag(31, 30);
  editor.commit();
  expect([...editor.takeDirty()]).toEqual([31, 30, 1, 1]);
});

it('REQ-010 and REQ-031 reject invalid layer positions and RGBA bytes without changing the project or history', () => {
  const editor = releasing(new WasmEditor('Test', 1, 1, PALETTE));
  editor.layer(0, 'add');
  editor.undo();
  const before = snapshot(editor);
  const invalid = expect.objectContaining({ name: 'InvalidNumber' });
  const reference = expect.objectContaining({ name: 'InvalidReference' });
  for (const bad of [-1, NaN, Infinity, 0.5, 2 ** 32, 2 ** 32 + 1]) {
    expect(() => editor.layer(bad, 'add')).toThrow(invalid);
    expect(() => editor.rename(bad, 'Sky')).toThrow(invalid);
    expect(() => editor.begin(0, bad, 'pencil', 0, 0, 1)).toThrow(invalid);
  }
  for (const bad of [1, 2 ** 32 - 1]) {
    expect(() => editor.layer(bad, 'up')).toThrow(reference);
    expect(() => editor.rename(bad, 'Sky')).toThrow(reference);
    expect(() => editor.begin(0, bad, 'pencil', 0, 0, 1)).toThrow(reference);
  }
  for (const bad of [-1, NaN, Infinity, 0.5, 256, 2 ** 32 + 1]) {
    expect(() => editor.setColor(bad, 1, 2, 3, 4)).toThrow(invalid);
    expect(() => editor.setColor(1, 1, 2, 3, bad)).toThrow(invalid);
    expect(() => editor.appendColor(bad, 2, 3, 4)).toThrow(invalid);
  }
  expect(() => editor.setColor(0, 1, 2, 3, 4)).toThrow(expect.objectContaining({ name: 'InvalidPalette' }));
  expect(() => editor.setColor(2, 1, 2, 3, 4)).toThrow(expect.objectContaining({ name: 'IndexOutsidePalette' }));
  expect(snapshot(editor)).toEqual(before);
  expect(editor.rgba(0, 0, 0, 1, 1)).toEqual(new Uint8Array(4));
  editor.redo();
  expect(snapshot(editor).layers).toHaveLength(2);
});

it('REQ-004 floats a copied block beyond the image and redraws only changed pixels until one commit', () => {
  const e = releasing(new WasmEditor('Test', 4, 1, PALETTE));
  e.begin(0, 0, 'pencil', 1, 0, 1);
  e.commit();
  e.takeDirty();
  e.selection(0, 0, 'copy', [0, 0, 2, 1]);
  e.paste(0, 0, -1, 0);
  expect(e.takeDirty()).toEqual(new Uint32Array([0, 0, 1, 1]));
  e.moveTo(2, 0);
  expect(e.takeDirty()).toEqual(new Uint32Array([0, 0, 4, 1]));
  expect(e.rgba(0, 3, 0, 1, 1)).toEqual(PALETTE.slice(4));
  expect(e.revision()).toBe(1n);
  e.commit();
  expect(e.pick(0, 3, 0)).toBe(1);
  e.undo();
  expect(e.pick(0, 3, 0)).toBe(0);
});

it('REQ-004 transforms the full floating selection before clipping and restores both ends on undo', () => {
  const e = releasing(new WasmEditor('Test', 4, 2, PALETTE));
  e.begin(0, 0, 'pencil', 0, 0, 1);
  e.commit();
  e.selection(0, 0, 'float', [0, 0, 2, 1]);
  e.transform('flipX');
  e.moveTo(-1, 0);
  e.transform('rotateRight');
  expect(e.bounds()).toEqual(new Int32Array([-1, 0, 1, 2]));
  e.moveTo(3, 0);
  expect(e.rgba(0, 3, 1, 1, 1)).toEqual(PALETTE.slice(4));
  e.transform('flipY');
  e.commit();
  expect([e.pick(0, 0, 0), e.pick(0, 3, 0)]).toEqual([0, 1]);
  e.undo();
  expect([e.pick(0, 0, 0), e.pick(0, 3, 0)]).toEqual([1, 0]);
});

it('REQ-004 preserves the clipboard and project when cut is rejected and replaces it on success', () => {
  const e = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  e.begin(0, 0, 'pencil', 0, 0, 1);
  e.commit();
  e.selection(0, 0, 'copy', [0, 0, 1, 1]);
  for (const [action, name] of [
    ['lock', 'LayerLocked'],
    ['visibility', 'LayerHidden'],
  ]) {
    e.layer(0, action);
    e.selection(0, 0, 'copy', [0, 0, 1, 1]);
    const before = snapshot(e);
    for (const op of ['cut', 'clear', 'float'])
      expect(() => e.selection(0, 0, op, [1, 0, 1, 1])).toThrow(expect.objectContaining({ name }));
    expect(() => e.paste(0, 0, 1, 0)).toThrow(expect.objectContaining({ name }));
    expect(snapshot(e)).toEqual(before);
    e.layer(0, action);
  }
  e.paste(0, 0, 1, 0);
  e.commit();
  expect(e.pick(0, 1, 0)).toBe(1);
  e.selection(0, 0, 'clear', [1, 0, 1, 1]);
  e.selection(0, 0, 'cut', [0, 0, 1, 1]);
  expect(e.pick(0, 0, 0)).toBe(0);
  e.paste(0, 0, 1, 0);
  e.commit();
  expect(e.pick(0, 1, 0)).toBe(1);
});

it('REQ-004 checks unsigned source rectangles and signed origins before replacing a preview', () => {
  const e = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  e.begin(0, 0, 'pencil', 0, 0, 1);
  e.commit();
  e.selection(0, 0, 'copy', [0, 0, 1, 1]);
  e.paste(0, 0, 1, 0);
  const before = snapshot(e);
  for (const bad of [NaN, 0.5, -(2 ** 31) - 1, 2 ** 31, Infinity]) {
    expect(() => e.moveTo(bad, 0)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    expect(() => e.paste(0, 0, 0, bad)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  }
  for (const bad of [NaN, -1, 0.5, 2 ** 32]) {
    expect(() => e.selection(0, 0, 'copy', [bad, 0, 1, 1])).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    expect(() => e.pick(0, 0, bad)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  }
  expect(() => e.selection(0, 0, 'copy', [0, 0, 0, 1])).toThrow(expect.objectContaining({ name: 'InvalidDimensions' }));
  expect(() => e.selection(0, 0, 'float', [1, 0, 2, 1])).toThrow(expect.objectContaining({ name: 'OutsideImage' }));
  expect(snapshot(e)).toEqual(before);
  expect(e.bounds()).toEqual(new Int32Array([1, 0, 1, 1]));
  expect(e.rgba(0, 1, 0, 1, 1)).toEqual(PALETTE.slice(4));
  e.moveTo(-(2 ** 31), 2 ** 31 - 1);
  e.cancel();
  expect(e.pick(0, 1, 0)).toBe(0);
});

it('REQ-004 rejects the whole paste even when the undone palette entry would be clipped', () => {
  const e = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  e.begin(0, 0, 'pencil', 0, 0, 1);
  e.commit();
  e.appendColor(1, 2, 3, 255);
  e.begin(0, 0, 'pencil', 1, 0, 2);
  e.commit();
  e.selection(0, 0, 'copy', [0, 0, 2, 1]);
  e.undo();
  e.undo();
  const before = snapshot(e);
  expect(() => e.paste(0, 0, 1, 0)).toThrow(expect.objectContaining({ name: 'IndexOutsidePalette' }));
  expect(snapshot(e)).toEqual(before);
  expect(e.rgba(0, 1, 0, 1, 1)).toEqual(new Uint8Array(4));
});

it('REQ-006 and REQ-027 reopen only valid UTF-8 JSON v3 without history and check size before reading', () => {
  const e = releasing(new WasmEditor('空', 3, 1, PALETTE));
  e.begin(0, 0, 'pencil', 2, 0, 1);
  e.commit();
  const bytes = e.json();
  const reopened = releasing(WasmEditor.openJson(bytes));
  expect([reopened.name(), reopened.width(), reopened.height(), reopened.canUndo()]).toEqual(['空', 3, 1, false]);
  expect(reopened.json()).toEqual(bytes);
  expect(() => WasmEditor.openJson(new TextEncoder().encode('{"schema_version":2}'))).toThrow(
    expect.objectContaining({ name: 'UnsupportedFormat', message: expect.stringContaining('schema_version 3') }),
  );
  bytes[new TextDecoder().decode(bytes).indexOf('空')] = 255;
  expect(() => WasmEditor.openJson(bytes)).toThrow(expect.objectContaining({ name: 'InvalidJson' }));
  WasmEditor.checkJsonSize(16 * 1024 * 1024);
  expect(() => WasmEditor.checkJsonSize(16 * 1024 * 1024 + 1)).toThrow(
    expect.objectContaining({ name: 'ResourceLimit' }),
  );
});

it('REQ-025 and REQ-007 export the visible composite at the original background dimensions', () => {
  const colors = new Uint8Array([0, 0, 0, 0, 0, 0, 255, 255, 255, 0, 0, 128]);
  const e = releasing(new WasmEditor('Scene', 3, 1, colors));
  e.begin(0, 0, 'fill', 0, 0, 1);
  e.commit();
  e.layer(0, 'add');
  e.begin(0, 1, 'pencil', 2, 0, 2);
  e.commit();
  const exported = () => {
    const image = releasing(WasmEditor.importPng('', e.png(0)).intoEditor());
    return [image.width(), image.height(), image.rgba(0, 0, 0, 3, 1).toHex()];
  };
  expect(exported()).toEqual([3, 1, '0000ffff0000ffff80007fff']);
  e.layer(1, 'visibility');
  expect(exported()).toEqual([3, 1, '0000ffff'.repeat(3)]);
});
it('REQ-006 and REQ-025 round-trip boundary sizes and export the last pixel', () => {
  for (const [width, height] of [
    [1, 1],
    [1024, 1],
    [1024, 1024],
  ]) {
    const e = releasing(new WasmEditor('Scene', width, height, PALETTE));
    e.begin(0, 0, 'pencil', width - 1, height - 1, 1);
    e.commit();
    const copy = releasing(WasmEditor.openJson(e.json()));
    expect(copy.pick(0, width - 1, height - 1)).toBe(1);
    expect(sizeInHeader(copy.png(0))).toEqual([width, height]);
  }
});

it('REQ-011 serializes only committed pixels during a stroke and a floating move without disturbing either preview', () => {
  const e = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  const empty = e.json();
  e.begin(0, 0, 'pencil', 0, 0, 1);
  expect(e.json()).toEqual(empty);
  expect(e.revision()).toBe(0n);
  e.commit();
  const drawn = e.json();
  expect(drawn).not.toEqual(empty);
  e.selection(0, 0, 'float', [0, 0, 1, 1]);
  e.moveTo(1, 0);
  expect(e.json()).toEqual(drawn);
  expect(e.revision()).toBe(1n);
  e.commit();
  expect(e.pick(0, 1, 0)).toBe(1);
});
it('REQ-027 checks PNG lengths before Wasm integer conversion and before decoding', () => {
  const limit = 16 * 1024 * 1024;
  WasmEditor.checkPngSize(limit);
  for (const size of [-1, NaN, 0.5, limit + 1, 2 ** 32]) {
    expect(() => WasmEditor.checkPngSize(size)).toThrow();
  }
  expect(() => WasmEditor.importPng('', new Uint8Array(limit + 1))).toThrow(/too large/);
});

it('REQ-017 lists the persisted frame IDs in display order', () => {
  const editor = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  const ids = snapshot(editor).frames;
  expect(ids).toHaveLength(1);
  expect(ids[0]).toMatch(/^[0-9a-f-]{36}$/);
  expect(snapshot(releasing(WasmEditor.openJson(editor.json()))).frames).toEqual(ids);
});

it('REQ-017 refuses a missing frame on every pixel path without changing the project', () => {
  const e = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  const before = e.json();
  const missing = expect.objectContaining({ name: 'InvalidReference' });
  expect(() => e.selection(0, 0, 'copy', new Float64Array(3))).toThrow(
    expect.objectContaining({ name: 'InvalidDimensions' }),
  );
  expect(() => e.png(1)).toThrow(missing);
  expect(() => e.pick(1, 0, 0)).toThrow(missing);
  expect(() => e.rgba(1, 0, 0, 1, 1)).toThrow(missing);
  expect(() => e.begin(1, 0, 'pencil', 0, 0, 1)).toThrow(missing);
  e.selection(0, 0, 'copy', [0, 0, 1, 1]);
  for (const op of ['float', 'clear', 'copy', 'cut'])
    expect(() => e.selection(1, 0, op, [0, 0, 1, 1])).toThrow(missing);
  expect(() => e.paste(1, 0, 0, 0)).toThrow(missing);
  expect(() => e.png(0.5)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  expect(e.json()).toEqual(before);
});

it('REQ-017 draws, saves and undoes only the requested frame of a project with several', () => {
  const source = releasing(new WasmEditor('Walk', 2, 1, PALETTE));
  const project = JSON.parse(new TextDecoder().decode(source.json()));
  const [image] = project.images;
  const [first] = image.frames;
  const second = { ...first, id: '00000000-0000-4000-8000-000000000002', duration_ms: 80 };
  image.frames = [first, second];
  image.ranges = [{ name: 'walk', from: first.id, to: second.id }];
  const editor = releasing(WasmEditor.openJson(new TextEncoder().encode(JSON.stringify(project))));
  const saved = () => JSON.parse(new TextDecoder().decode(editor.json())).images[0];
  expect(saved()).toEqual(image);
  editor.begin(1, 0, 'pencil', 1, 0, 1);
  expect(editor.rgba(1, 1, 0, 1, 1)).toEqual(PALETTE.slice(4));
  expect(editor.frameRgba(1)).toEqual(new Uint8Array(8));
  editor.commit();
  expect(editor.frameRgba(1).slice(4)).toEqual(PALETTE.slice(4));
  expect(editor.frameRgba(0)).toEqual(new Uint8Array(8));
  const drawn = { ...second, cels: [{ ...first.cels[0], pixels: '0001' }] };
  expect(saved()).toEqual({ ...image, frames: [first, drawn] });
  expect(editor.undo()).toBe(1);
  expect(saved()).toEqual(image);
});

it('REQ-017 adds, duplicates and deletes frames, one undo each, and says why a deletion is refused', () => {
  const editor = releasing(new WasmEditor('Walk', 2, 1, PALETTE));
  const [first] = editor.frames();
  editor.begin(0, 0, 'pencil', 0, 0, 1);
  editor.commit();
  editor.frame(first, 'duplicateFrame');
  editor.frame(first, 'addFrame');
  const pixels = () =>
    editor.frames().map((_, index) => [...editor.frameRgba(index)].filter((_value, i) => i % 4 === 3));
  expect(editor.frames()[0]).toBe(first);
  expect(pixels()).toEqual([
    [255, 0],
    [0, 0],
    [255, 0],
  ]);
  editor.begin(2, 0, 'pencil', 1, 0, 1);
  editor.commit();
  editor.frame(first, 'deleteFrame');
  expect(pixels()).toEqual([
    [0, 0],
    [255, 255],
  ]);
  editor.undo();
  editor.undo();
  expect(pixels()[0]).toEqual([255, 0]);
  expect(pixels()[2]).toEqual([255, 0]);
  editor.layer(0, 'lock');
  const before = [editor.json(), editor.revision()];
  expect(() => editor.frame(first, 'deleteFrame')).toThrow(
    expect.objectContaining({ name: 'LayerLocked', message: expect.stringContaining('"Layer 1"') }),
  );
  const missing = expect.objectContaining({ name: 'InvalidReference' });
  for (const id of ['frame-1', '00000000-0000-4000-8000-000000000009'])
    expect(() => editor.frame(id, 'addFrame')).toThrow(missing);
  expect([editor.json(), editor.revision()]).toEqual(before);
});

it('REQ-017 moves a frame and changes its time through the core, one undo each', () => {
  const editor = releasing(new WasmEditor('Walk', 1, 1, PALETTE));
  const [first] = editor.frames();
  editor.frame(first, 'addFrame');
  const [, second] = editor.frames();
  const listed = () => [editor.frames(), [...editor.durations()]];
  editor.setDuration(first, 80);
  expect(listed()).toEqual([
    [first, second],
    [80, 100],
  ]);
  editor.frame(first, 'moveFrameRight');
  expect(listed()).toEqual([
    [second, first],
    [100, 80],
  ]);
  editor.frame(first, 'moveFrameLeft');
  editor.undo();
  editor.undo();
  expect(listed()).toEqual([
    [first, second],
    [80, 100],
  ]);
  const before = [editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()];
  for (const milliseconds of [0, 60001, 1.5, NaN, -1, 2 ** 32 + 80])
    expect(() => editor.setDuration(first, milliseconds)).toThrow(
      expect.objectContaining({ name: 'InvalidInput', message: expect.stringContaining('from 1 to 60000') }),
    );
  const missing = expect.objectContaining({ name: 'InvalidReference' });
  expect(() => editor.frame(first, 'moveFrameLeft')).toThrow(missing);
  expect(() => editor.frame(second, 'moveFrameRight')).toThrow(missing);
  editor.setDuration(first, 80);
  expect([editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()]).toEqual(before);
});

it('REQ-017 adds, changes and deletes a named range by frame ID and lists it, one undo each', () => {
  const editor = releasing(new WasmEditor('Walk', 1, 1, PALETTE));
  const [first] = editor.frames();
  editor.frame(first, 'addFrame');
  const [, second] = editor.frames();
  const listed = () => snapshot(editor).ranges;
  expect(listed()).toEqual([]);
  editor.setRange(undefined, '歩く', first, second);
  editor.setRange(undefined, 'stand', first, first);
  editor.setRange('歩く', 'walk', second, second);
  const stand = { name: 'stand', from: first, to: first };
  expect(listed()).toEqual([{ name: 'walk', from: second, to: second }, stand]);
  editor.deleteRange('walk');
  expect(listed()).toEqual([stand]);
  editor.undo();
  editor.undo();
  expect(listed()).toEqual([{ name: '歩く', from: first, to: second }, stand]);
  const before = [editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()];
  for (const [previous, name, from, to, kind, reason] of [
    [undefined, 'stand', first, second, 'InvalidInput', 'already has the name "stand"'],
    ['stand', ' ', first, second, 'InvalidLayerName', 'range name'],
    ['stand', 'run', second, first, 'InvalidReference', 'starts after it ends'],
    ['walk', 'run', first, second, 'InvalidReference', 'no range has the name "walk"'],
    [undefined, 'run', first, 'frame-2', 'InvalidReference', ''],
  ] as const)
    expect(() => editor.setRange(previous, name, from, to)).toThrow(
      expect.objectContaining({ name: kind, message: expect.stringContaining(reason) }),
    );
  expect(() => editor.deleteRange('walk')).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
  editor.setRange('stand', 'stand', first, first);
  expect([editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()]).toEqual(before);
});

it('REQ-017 answers the frame shown at a time of playback, dropping parts of a millisecond, and changes nothing', () => {
  const editor = releasing(new WasmEditor('Walk', 1, 1, PALETTE));
  const [first] = editor.frames();
  editor.frame(first, 'addFrame');
  const [, second] = editor.frames();
  editor.setDuration(first, 120);
  editor.setDuration(second, 80);
  editor.setRange(undefined, 'stand', second, second);
  editor.undo();
  editor.redo();
  const before = [editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()];
  expect([0, 119.99, 120, 199.9, 200, 1e15 + 119].map((elapsedMs) => editor.frameAt(undefined, elapsedMs))).toEqual([
    0, 0, 1, 1, 0, 0,
  ]);
  expect([0, 80, 12_345.6].map((elapsedMs) => editor.frameAt('stand', elapsedMs))).toEqual([1, 1, 1]);
  expect(() => editor.frameAt('walk', 0)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
  expect([editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()]).toEqual(before);
});

it('REQ-018 arranges every frame by the core and refuses columns with its reason', () => {
  const editor = releasing(new WasmEditor('Walk', 2, 1, PALETTE));
  editor.begin(0, 0, 'pencil', 1, 0, 1);
  editor.commit();
  editor.frame(editor.frames()[0], 'duplicateFrame');
  editor.frame(editor.frames()[1], 'addFrame');
  const revision = editor.revision();
  expect([...editor.sheetLayout()]).toEqual([3, 1, 6, 1]);
  expect([...editor.sheetLayout(2)]).toEqual([2, 2, 4, 2]);
  const dot = [51, 68, 85, 255];
  const clear = [0, 0, 0, 0];
  expect([...editor.sheetRgba(2)]).toEqual([clear, dot, clear, dot, clear, clear, clear, clear].flat());
  const [png, json] = editor.sheetFiles(2, 'sheet.png');
  expect(sizeInHeader(png)).toEqual([4, 2]);
  expect(JSON.parse(json).meta).toMatchObject({ image: 'sheet.png', size: { w: 4, h: 2 } });
  for (const bad of [0, 4, -1, 1.5, Number.NaN, 2 ** 32 + 1]) {
    const refusal = expect.objectContaining({ name: 'InvalidInput', message: expect.stringContaining('from 1 to 3') });
    expect(() => editor.sheetLayout(bad)).toThrow(refusal);
    expect(() => editor.sheetRgba(bad)).toThrow(refusal);
    expect(() => editor.sheetFiles(bad, 'sheet.png')).toThrow(refusal);
  }
  expect(editor.revision()).toBe(revision);
});

it('REQ-033 forgets what was copied when the image is left', () => {
  const editor = releasing(new WasmEditor('Test', 2, 1, PALETTE));
  editor.selection(0, 0, 'copy', [0, 0, 1, 1]);
  editor.leaveImage();
  expect(() => editor.paste(0, 0, 1, 0)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
});

it('REQ-033 names the image by the ID it is saved with', () => {
  const editor = releasing(new WasmEditor('Test', 1, 1, PALETTE));
  const [image] = JSON.parse(new TextDecoder().decode(editor.json())).images;
  expect(editor.imageId()).toBe(image.id);
  const reopened = releasing(WasmEditor.openJson(new Uint8Array(editor.json())));
  expect(reopened.imageId()).toBe(image.id);
});

it.each([
  ['nothing unfinished', () => {}, [1, 0, 0, 0], 0n],
  ['an unfinished stroke', (editor: WasmEditor) => editor.begin(0, 0, 'pencil', 2, 0, 1), [1, 0, 0, 0], 0n],
  [
    'a floating selection',
    (editor: WasmEditor) => {
      editor.selection(0, 0, 'float', [0, 0, 1, 1]);
      editor.moveTo(3, 0);
    },
    [0, 0, 0, 1],
    1n,
  ],
] as const)('REQ-033 leaves the image with %s settled, without history', (_what, start, expected, raised) => {
  const editor = releasing(new WasmEditor('Test', 4, 1, PALETTE));
  for (const x of [0, 1]) {
    editor.begin(0, 0, 'pencil', x, 0, 1);
    editor.commit();
  }
  editor.undo();
  const drawn = editor.revision();
  start(editor);
  editor.leaveImage();
  const alphas = [...editor.frameRgba(0)].filter((_, index) => index % 4 === 3).map((alpha) => Number(alpha > 0));
  expect(alphas).toEqual(expected);
  expect(editor.revision() - drawn).toBe(raised);
  expect([editor.canUndo(), editor.canRedo()]).toEqual([false, false]);
  editor.layer(0, 'lock');
  editor.leaveImage();
  expect([editor.canUndo(), editor.revision()]).toEqual([false, drawn + raised + 1n]);
});
