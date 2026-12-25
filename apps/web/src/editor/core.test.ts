import { describe, expect, it } from 'vitest';

import { celToPng, renderCel, WasmEditor, snapshot, loadCore } from './core';

const PALETTE = new Uint8Array([0, 0, 0, 0, 0x33, 0x44, 0x55, 0xff]);
const PALETTE_WITH_A_STRAY_BYTE = new Uint8Array([0, 0, 0, 0, 0x33]);
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

function sizeInHeader(png: Uint8Array): [number, number] {
  const header = new DataView(png.buffer, png.byteOffset, png.byteLength);
  return [header.getUint32(16), header.getUint32(20)];
}

describe('renderCel', () => {
  it('turns palette indices into RGBA through the wasm core', () => {
    expect(renderCel(new Uint8Array([1, 0]), PALETTE)).toEqual(
      new Uint8ClampedArray([0x33, 0x44, 0x55, 0xff, 0, 0, 0, 0]),
    );
  });

  it('refuses an index outside the palette', () => {
    expect(() => renderCel(new Uint8Array([2]), PALETTE)).toThrow(/outside the palette/);
  });

  it('refuses a palette that is not whole RGBA entries', () => {
    expect(() => renderCel(new Uint8Array([0]), PALETTE_WITH_A_STRAY_BYTE)).toThrow(/four RGBA bytes/);
  });
});

describe('celToPng', () => {
  it('keeps an opaque palette entry zero in the native one-pixel PNG', () => {
    const png = celToPng(1, new Uint8Array([0]), new Uint8Array([1, 2, 3, 255]));
    expect(png.toHex()).toBe(
      '89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c63616462fe0f000128010a1dbc9da40000000049454e44ae426082',
    );
  });

  it('refuses zero width and oversized previews', () => {
    expect(() => celToPng(0, new Uint8Array([0]), PALETTE)).toThrow(/fill rows/);
    expect(() => celToPng(1025, new Uint8Array(1025), PALETTE)).toThrow(/resource limit/);
    expect(() => renderCel(new Uint8Array(1024 * 1024 + 1), PALETTE)).toThrow(/resource limit/);
  });

  it('encodes a cel as a PNG of its width and rows through the wasm core', () => {
    const png = celToPng(3, new Uint8Array([1, 0, 1, 0, 1, 0]), PALETTE);

    expect(Array.from(png.subarray(0, 8))).toEqual(PNG_SIGNATURE);
    expect(sizeInHeader(png)).toEqual([3, 2]);
  });

  it('refuses pixels that do not fill rows of the width', () => {
    expect(() => celToPng(2, new Uint8Array([0, 1, 0]), PALETTE)).toThrow(/fill rows/);
  });

  it('refuses a palette that is not whole RGBA entries', () => {
    expect(() => celToPng(1, new Uint8Array([0]), PALETTE_WITH_A_STRAY_BYTE)).toThrow(/four RGBA bytes/);
  });
});

it('REQ-008 paints one pixel through the Wasm editor', () => {
  const editor = new WasmEditor('Test', 2, 1, PALETTE);
  try {
    editor.begin(0, 'pencil', 1, 0, 1);
    editor.commit();
    expect(editor.rgba(0, 0, 2, 1)).toEqual(new Uint8Array([0, 0, 0, 0, 51, 68, 85, 255]));
  } finally {
    editor.free();
  }
});

it('REQ-008 refuses invalid numbers before conversion to unsigned coordinates or colors', () => {
  const editor = new WasmEditor('Test', 2, 1, PALETTE);
  try {
    for (const bad of [-1, Number.NaN, Infinity, -Infinity, 0.5, 2 ** 32, 2 ** 32 + 1]) {
      expect(() => editor.begin(0, 'pencil', bad, 0, 1)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
      expect(() => editor.rgba(0, bad, 1, 1)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
      expect(() => new WasmEditor('Test', bad, 1, PALETTE)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
      expect(() => editor.begin(0, 'pencil', 0, 0, bad)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    }
    expect(() => editor.begin(0, 'pencil', 0, 0, 256)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    expect(() => editor.begin(0, 'pencil', 2, 0, 1)).toThrow(expect.objectContaining({ name: 'OutsideImage' }));
    expect(editor.rgba(0, 0, 2, 1)).toEqual(new Uint8Array(8));
  } finally {
    editor.free();
  }
});

it('REQ-008 transfers only changed pixels during a stroke and reports history availability', () => {
  const editor = new WasmEditor('Test', 4, 2, PALETTE);
  try {
    editor.begin(0, 'pencil', 0, 0, 1);
    expect([...editor.takeDirty()]).toEqual([0, 0, 1, 1]);
    editor.drag(3, 0);
    expect([...editor.takeDirty()]).toEqual([1, 0, 3, 1]);
    expect(editor.revision()).toBe(0n);
    editor.cancel();
    expect([...editor.takeDirty()]).toEqual([0, 0, 4, 1]);
    expect(editor.canUndo()).toBe(false);
    editor.begin(0, 'pencil', 0, 0, 1);
    editor.commit();
    expect(editor.revision()).toBe(1n);
    editor.undo();
    expect(editor.canRedo()).toBe(true);
    editor.redo();
    expect(editor.revision()).toBe(3n);
  } finally {
    editor.free();
  }
});

it('REQ-008 keeps JS-owned RGBA across real Wasm memory growth', async () => {
  const { memory } = await loadCore();
  const editor = new WasmEditor('Test', 1, 1, PALETTE);
  try {
    editor.begin(0, 'pencil', 0, 0, 1);
    const rgba = editor.rgba(0, 0, 1, 1);
    const size = memory.buffer.byteLength;
    memory.grow(1);
    expect(memory.buffer.byteLength).toBeGreaterThan(size);
    expect([...rgba]).toEqual([51, 68, 85, 255]);
    for (const bad of [NaN, Infinity, 0.1, 2 ** 32, -(2 ** 31) - 1]) {
      expect(() => editor.drag(bad, 0)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    }
  } finally {
    editor.free();
  }
});

it('REQ-008 uses the selected drawing tool including erase and fill through Wasm', () => {
  const editor = new WasmEditor('Test', 3, 3, PALETTE);
  try {
    for (const [tool, expected] of [
      ['rectangle', [1, 1, 1, 1, 0, 1, 1, 1, 1]],
      ['fill', [1, 1, 1, 1, 1, 1, 1, 1, 1]],
      ['eraser', [0, 1, 1, 1, 0, 1, 1, 1, 0]],
      ['line', [1, 1, 1, 1, 1, 1, 1, 1, 1]],
    ] as const) {
      const start = tool === 'fill' ? 1 : 0;
      editor.begin(0, tool, start, start, 1);
      if (tool !== 'fill') editor.drag(2, 2);
      editor.commit();
      expect([...editor.rgba(0, 0, 3, 3)]).toEqual(
        expected.flatMap((color) => (color ? [51, 68, 85, 255] : [0, 0, 0, 0])),
      );
    }
  } finally {
    editor.free();
  }
});

it('REQ-008 rejects untyped palette arrays before Wasm can truncate their components', () => {
  expect(() => Reflect.construct(WasmEditor, ['Test', 1, 1, [0, 0, 0, 0, 256, -1, 1.2, 255]])).toThrow(
    expect.objectContaining({ name: 'InvalidPalette' }),
  );
});

it('REQ-008 keeps only unpainted segments dirty when committing a long stroke', () => {
  const editor = new WasmEditor('Test', 32, 32, PALETTE);
  try {
    editor.begin(0, 'pencil', 0, 0, 1);
    editor.drag(31, 31);
    expect([...editor.takeDirty()]).toEqual([0, 0, 32, 32]);
    editor.drag(31, 30);
    editor.commit();
    expect([...editor.takeDirty()]).toEqual([31, 30, 1, 1]);
  } finally {
    editor.free();
  }
});

it('REQ-010 and REQ-031 reject invalid layer positions and RGBA bytes without changing the project or history', () => {
  const editor = new WasmEditor('Test', 1, 1, PALETTE);
  try {
    editor.layer(0, 'add');
    editor.undo();
    const before = snapshot(editor);
    const invalid = expect.objectContaining({ name: 'InvalidNumber' });
    const reference = expect.objectContaining({ name: 'InvalidReference' });
    for (const bad of [-1, NaN, Infinity, 0.5, 2 ** 32, 2 ** 32 + 1]) {
      expect(() => editor.layer(bad, 'add')).toThrow(invalid);
      expect(() => editor.rename(bad, 'Sky')).toThrow(invalid);
      expect(() => editor.begin(bad, 'pencil', 0, 0, 1)).toThrow(invalid);
    }
    for (const bad of [1, 2 ** 32 - 1]) {
      expect(() => editor.layer(bad, 'up')).toThrow(reference);
      expect(() => editor.rename(bad, 'Sky')).toThrow(reference);
      expect(() => editor.begin(bad, 'pencil', 0, 0, 1)).toThrow(reference);
    }
    for (const bad of [-1, NaN, Infinity, 0.5, 256, 2 ** 32 + 1]) {
      expect(() => editor.setColor(bad, 1, 2, 3, 4)).toThrow(invalid);
      expect(() => editor.setColor(1, 1, 2, 3, bad)).toThrow(invalid);
      expect(() => editor.appendColor(bad, 2, 3, 4)).toThrow(invalid);
    }
    expect(() => editor.setColor(0, 1, 2, 3, 4)).toThrow(expect.objectContaining({ name: 'InvalidPalette' }));
    expect(() => editor.setColor(2, 1, 2, 3, 4)).toThrow(expect.objectContaining({ name: 'IndexOutsidePalette' }));
    expect(snapshot(editor)).toEqual(before);
    expect(editor.rgba(0, 0, 1, 1)).toEqual(new Uint8Array(4));
    editor.redo();
    expect(snapshot(editor).layers).toHaveLength(2);
  } finally {
    editor.free();
  }
});

it('REQ-004 floats a copied block beyond the image and redraws only changed pixels until one commit', () => {
  const e = new WasmEditor('Test', 4, 1, PALETTE);
  try {
    e.begin(0, 'pencil', 1, 0, 1);
    e.commit();
    e.takeDirty();
    e.selection(0, 'copy', 0, 0, 2, 1);
    e.paste(0, -1, 0);
    expect(e.takeDirty()).toEqual(new Uint32Array([0, 0, 1, 1]));
    e.moveTo(2, 0);
    expect(e.takeDirty()).toEqual(new Uint32Array([0, 0, 4, 1]));
    expect(e.rgba(3, 0, 1, 1)).toEqual(PALETTE.slice(4));
    expect(e.revision()).toBe(1n);
    e.commit();
    expect(e.pick(3, 0)).toBe(1);
    e.undo();
    expect(e.pick(3, 0)).toBe(0);
  } finally {
    e.free();
  }
});

it('REQ-004 transforms the full floating selection before clipping and restores both ends on undo', () => {
  const e = new WasmEditor('Test', 4, 2, PALETTE);
  try {
    e.begin(0, 'pencil', 0, 0, 1);
    e.commit();
    e.selection(0, 'float', 0, 0, 2, 1);
    e.transform('flipX');
    e.moveTo(-1, 0);
    e.transform('rotateRight');
    expect(e.bounds()).toEqual(new Int32Array([-1, 0, 1, 2]));
    e.moveTo(3, 0);
    expect(e.rgba(3, 1, 1, 1)).toEqual(PALETTE.slice(4));
    e.transform('flipY');
    e.commit();
    expect([e.pick(0, 0), e.pick(3, 0)]).toEqual([0, 1]);
    e.undo();
    expect([e.pick(0, 0), e.pick(3, 0)]).toEqual([1, 0]);
  } finally {
    e.free();
  }
});

it('REQ-004 preserves the clipboard and project when cut is rejected and replaces it on success', () => {
  const e = new WasmEditor('Test', 2, 1, PALETTE);
  try {
    e.begin(0, 'pencil', 0, 0, 1);
    e.commit();
    e.selection(0, 'copy', 0, 0, 1, 1);
    for (const [action, name] of [
      ['lock', 'LayerLocked'],
      ['visibility', 'LayerHidden'],
    ]) {
      e.layer(0, action);
      e.selection(0, 'copy', 0, 0, 1, 1);
      const before = snapshot(e);
      for (const op of ['cut', 'clear', 'float'])
        expect(() => e.selection(0, op, 1, 0, 1, 1)).toThrow(expect.objectContaining({ name }));
      expect(() => e.paste(0, 1, 0)).toThrow(expect.objectContaining({ name }));
      expect(snapshot(e)).toEqual(before);
      e.layer(0, action);
    }
    e.paste(0, 1, 0);
    e.commit();
    expect(e.pick(1, 0)).toBe(1);
    e.selection(0, 'clear', 1, 0, 1, 1);
    e.selection(0, 'cut', 0, 0, 1, 1);
    expect(e.pick(0, 0)).toBe(0);
    e.paste(0, 1, 0);
    e.commit();
    expect(e.pick(1, 0)).toBe(1);
  } finally {
    e.free();
  }
});

it('REQ-004 checks unsigned source rectangles and signed origins before replacing a preview', () => {
  const e = new WasmEditor('Test', 2, 1, PALETTE);
  try {
    e.begin(0, 'pencil', 0, 0, 1);
    e.commit();
    e.selection(0, 'copy', 0, 0, 1, 1);
    e.paste(0, 1, 0);
    const before = snapshot(e);
    for (const bad of [NaN, 0.5, -(2 ** 31) - 1, 2 ** 31, Infinity]) {
      expect(() => e.moveTo(bad, 0)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
      expect(() => e.paste(0, 0, bad)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    }
    for (const bad of [NaN, -1, 0.5, 2 ** 32]) {
      expect(() => e.selection(0, 'copy', bad, 0, 1, 1)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
      expect(() => e.pick(0, bad)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    }
    expect(() => e.selection(0, 'copy', 0, 0, 0, 1)).toThrow(expect.objectContaining({ name: 'InvalidDimensions' }));
    expect(() => e.selection(0, 'float', 1, 0, 2, 1)).toThrow(expect.objectContaining({ name: 'OutsideImage' }));
    expect(snapshot(e)).toEqual(before);
    expect(e.bounds()).toEqual(new Int32Array([1, 0, 1, 1]));
    expect(e.rgba(1, 0, 1, 1)).toEqual(PALETTE.slice(4));
    e.moveTo(-(2 ** 31), 2 ** 31 - 1);
    e.cancel();
    expect(e.pick(1, 0)).toBe(0);
  } finally {
    e.free();
  }
});

it('REQ-004 rejects the whole paste even when the undone palette entry would be clipped', () => {
  const e = new WasmEditor('Test', 2, 1, PALETTE);
  try {
    e.begin(0, 'pencil', 0, 0, 1);
    e.commit();
    e.appendColor(1, 2, 3, 255);
    e.begin(0, 'pencil', 1, 0, 2);
    e.commit();
    e.selection(0, 'copy', 0, 0, 2, 1);
    e.undo();
    e.undo();
    const before = snapshot(e);
    expect(() => e.paste(0, 1, 0)).toThrow(expect.objectContaining({ name: 'IndexOutsidePalette' }));
    expect(snapshot(e)).toEqual(before);
    expect(e.rgba(1, 0, 1, 1)).toEqual(new Uint8Array(4));
  } finally {
    e.free();
  }
});

it('REQ-006 and REQ-027 reopen only valid UTF-8 JSON v2 without history and check size before reading', () => {
  const e = new WasmEditor('空', 3, 1, PALETTE);
  try {
    e.begin(0, 'pencil', 2, 0, 1);
    e.commit();
    const bytes = e.json();
    const reopened = WasmEditor.openJson(bytes);
    try {
      expect([reopened.name(), reopened.width(), reopened.height(), reopened.canUndo()]).toEqual(['空', 3, 1, false]);
      expect(reopened.json()).toEqual(bytes);
    } finally {
      reopened.free();
    }
    expect(() => WasmEditor.openJson(new TextEncoder().encode('{"schema_version":1}'))).toThrow(
      expect.objectContaining({ name: 'UnsupportedFormat' }),
    );
    expect(() => WasmEditor.openJson(new Uint8Array([255]))).toThrow(expect.objectContaining({ name: 'InvalidJson' }));
    WasmEditor.checkJsonSize(16 * 1024 * 1024);
    expect(() => WasmEditor.checkJsonSize(16 * 1024 * 1024 + 1)).toThrow(
      expect.objectContaining({ name: 'ResourceLimit' }),
    );
  } finally {
    e.free();
  }
});

it('REQ-025 and REQ-007 export the visible composite at the original background dimensions', () => {
  const colors = new Uint8Array([0, 0, 0, 0, 0, 0, 255, 255, 255, 0, 0, 128]);
  const e = new WasmEditor('Scene', 3, 1, colors);
  try {
    e.begin(0, 'fill', 0, 0, 1);
    e.commit();
    e.layer(0, 'add');
    e.begin(1, 'pencil', 2, 0, 2);
    e.commit();
    expect(e.png()).toEqual(
      celToPng(3, new Uint8Array([1, 1, 2]), new Uint8Array([0, 0, 0, 0, 0, 0, 255, 255, 128, 0, 127, 255])),
    );
    e.layer(1, 'visibility');
    expect(e.png()).toEqual(celToPng(3, new Uint8Array([1, 1, 1]), colors));
  } finally {
    e.free();
  }
});
it('REQ-006 and REQ-025 round-trip boundary sizes and export the last pixel', () => {
  for (const [width, height] of [
    [1, 1],
    [1024, 1],
    [1024, 1024],
  ]) {
    const e = new WasmEditor('Scene', width, height, PALETTE);
    try {
      e.begin(0, 'pencil', width - 1, height - 1, 1);
      e.commit();
      const copy = WasmEditor.openJson(e.json());
      try {
        expect(copy.pick(width - 1, height - 1)).toBe(1);
        expect(sizeInHeader(copy.png())).toEqual([width, height]);
      } finally {
        copy.free();
      }
    } finally {
      e.free();
    }
  }
});

it('REQ-011 serializes only committed pixels during a stroke and a floating move without disturbing either preview', () => {
  const e = new WasmEditor('Test', 2, 1, PALETTE);
  try {
    const empty = e.json();
    e.begin(0, 'pencil', 0, 0, 1);
    expect(e.json()).toEqual(empty);
    expect(e.revision()).toBe(0n);
    e.commit();
    const drawn = e.json();
    expect(drawn).not.toEqual(empty);
    e.selection(0, 'float', 0, 0, 1, 1);
    e.moveTo(1, 0);
    expect(e.json()).toEqual(drawn);
    expect(e.revision()).toBe(1n);
    e.commit();
    expect(e.pick(1, 0)).toBe(1);
  } finally {
    e.free();
  }
});
it('REQ-027 checks PNG lengths before Wasm integer conversion and before decoding', () => {
  const limit = 16 * 1024 * 1024;
  WasmEditor.checkPngSize(limit);
  for (const size of [-1, NaN, 0.5, limit + 1, 2 ** 32]) {
    expect(() => WasmEditor.checkPngSize(size)).toThrow();
  }
  expect(() => WasmEditor.importPng('', new Uint8Array(limit + 1))).toThrow(/too large/);
});
