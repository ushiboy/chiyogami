import { describe, expect, it, onTestFinished } from 'vitest';

import { itemSnapshot, listImages, listMaps, loadCore, snapshot, WasmEditor } from './core';
import {
  HERO,
  projectWithImage,
  revisionOf,
  TOWN,
  TOWN_PROJECT,
  TOWN_WITH_MAP,
  townWithMapAsLargeAsCanBeSaved,
  TREE,
  TREE_FRAME,
  TREE_LAST_FRAME,
  VILLAGE,
} from './townForTests';

const PALETTE = new Uint8Array([0, 0, 0, 0, 0x33, 0x44, 0x55, 0xff]);

function sizeInHeader(png: Uint8Array): [number, number] {
  const header = new DataView(png.buffer, png.byteOffset, png.byteLength);
  return [header.getUint32(16), header.getUint32(20)];
}

function releasing(editor: WasmEditor) {
  onTestFinished(() => editor.free());
  return editor;
}

it('REQ-001 creates an empty project by name and refuses addFirstImageOf from an empty project', () => {
  const empty = releasing(new WasmEditor('Empty'));
  expect([empty.name(), empty.images(), empty.revision()]).toEqual(['Empty', [], 0n]);
  const target = town();
  refused(() => target.addFirstImageOf(empty), 'InvalidReference', /./);
});

it('REQ-008 paints one pixel through the Wasm editor', () => {
  const editor = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = editor.images();
  editor.begin(image, 0, 0, 'pencil', [1, 0], 1);
  editor.commit();
  expect(editor.rgba(image, 0, 0, 0, 2, 1)).toEqual(new Uint8Array([0, 0, 0, 0, 51, 68, 85, 255]));
});

it('REQ-008 refuses invalid numbers before conversion to unsigned coordinates or colors', () => {
  const editor = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = editor.images();
  for (const bad of [-1, Number.NaN, Infinity, -Infinity, 0.5, 2 ** 32, 2 ** 32 + 1]) {
    expect(() => editor.begin(image, 0, 0, 'pencil', [bad, 0], 1)).toThrow(
      expect.objectContaining({ name: 'InvalidNumber' }),
    );
    expect(() => editor.rgba(image, 0, 0, bad, 1, 1)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    expect(() => editor.addImage('Image 1', bad, 1, PALETTE)).toThrow(
      expect.objectContaining({ name: 'InvalidNumber' }),
    );
    expect(() => editor.begin(image, 0, 0, 'pencil', [0, 0], bad)).toThrow(
      expect.objectContaining({ name: 'InvalidNumber' }),
    );
  }
  expect(() => editor.begin(image, 0, 0, 'pencil', [0, 0], 256)).toThrow(
    expect.objectContaining({ name: 'InvalidNumber' }),
  );
  expect(() => editor.begin(image, 0, 0, 'pencil', [2, 0], 1)).toThrow(
    expect.objectContaining({ name: 'OutsideImage' }),
  );
  expect(editor.rgba(image, 0, 0, 0, 2, 1)).toEqual(new Uint8Array(8));
});

it('REQ-008 transfers only changed pixels during a stroke and reports history availability', () => {
  const editor = releasing(projectWithImage('Test', 4, 2, PALETTE));
  const [image] = editor.images();
  editor.begin(image, 0, 0, 'pencil', [0, 0], 1);
  expect([...editor.takeDirty(image)]).toEqual([0, 0, 1, 1]);
  editor.drag(3, 0);
  expect([...editor.takeDirty(image)]).toEqual([1, 0, 3, 1]);
  expect(editor.revision()).toBe(0n);
  editor.cancel();
  expect([...editor.takeDirty(image)]).toEqual([0, 0, 4, 1]);
  expect(editor.canUndo()).toBe(false);
  editor.begin(image, 0, 0, 'pencil', [0, 0], 1);
  editor.commit();
  expect(editor.revision()).toBe(1n);
  editor.undo();
  expect(editor.canRedo()).toBe(true);
  editor.redo();
  expect(editor.revision()).toBe(3n);
});

it('REQ-008 keeps JS-owned RGBA across real Wasm memory growth', async () => {
  const { memory } = await loadCore();
  const editor = releasing(projectWithImage('Test', 1, 1, PALETTE));
  const [image] = editor.images();
  editor.begin(image, 0, 0, 'pencil', [0, 0], 1);
  const rgba = editor.rgba(image, 0, 0, 0, 1, 1);
  const size = memory.buffer.byteLength;
  memory.grow(1);
  expect(memory.buffer.byteLength).toBeGreaterThan(size);
  expect([...rgba]).toEqual([51, 68, 85, 255]);
  for (const bad of [NaN, Infinity, 0.1, 2 ** 32, -(2 ** 31) - 1]) {
    expect(() => editor.drag(bad, 0)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  }
});

it('REQ-008 uses the selected drawing tool including erase and fill through Wasm', () => {
  const editor = releasing(projectWithImage('Test', 3, 3, PALETTE));
  const [image] = editor.images();
  for (const [tool, expected] of [
    ['rectangle', [1, 1, 1, 1, 0, 1, 1, 1, 1]],
    ['fill', [1, 1, 1, 1, 1, 1, 1, 1, 1]],
    ['eraser', [0, 1, 1, 1, 0, 1, 1, 1, 0]],
    ['line', [1, 1, 1, 1, 1, 1, 1, 1, 1]],
  ] as const) {
    const start = tool === 'fill' ? 1 : 0;
    editor.begin(image, 0, 0, tool, [start, start], 1);
    if (tool !== 'fill') editor.drag(2, 2);
    editor.commit();
    expect([...editor.rgba(image, 0, 0, 0, 3, 3)]).toEqual(
      expected.flatMap((color) => (color ? [51, 68, 85, 255] : [0, 0, 0, 0])),
    );
  }
});

it('REQ-008 rejects untyped palette arrays before Wasm can truncate their components', () => {
  const editor = releasing(new WasmEditor('Test'));
  expect(() => Reflect.apply(editor.addImage, editor, ['Image 1', 1, 1, [0, 0, 0, 0, 256, -1, 1.2, 255]])).toThrow(
    expect.objectContaining({ name: 'InvalidPalette' }),
  );
});

it.each([
  ['a stray byte', new Uint8Array([0, 0, 0, 0, 0x33])],
  ['no entry', new Uint8Array()],
])('REQ-001 refuses a palette with %s', (_, palette) => {
  const editor = releasing(new WasmEditor('Test'));
  expect(() => editor.addImage('Image 1', 1, 1, palette)).toThrow(expect.objectContaining({ name: 'InvalidPalette' }));
});

it('REQ-008 keeps only unpainted segments dirty when committing a long stroke', () => {
  const editor = releasing(projectWithImage('Test', 32, 32, PALETTE));
  const [image] = editor.images();
  editor.begin(image, 0, 0, 'pencil', [0, 0], 1);
  editor.drag(31, 31);
  expect([...editor.takeDirty(image)]).toEqual([0, 0, 32, 32]);
  editor.drag(31, 30);
  editor.commit();
  expect([...editor.takeDirty(image)]).toEqual([31, 30, 1, 1]);
});

it('REQ-010 and REQ-031 reject invalid layer positions and RGBA bytes without changing the project or history', () => {
  const editor = releasing(projectWithImage('Test', 1, 1, PALETTE));
  const [image] = editor.images();
  editor.layer(image, 0, 'add');
  editor.undo();
  const before = snapshot(editor, image);
  const invalid = expect.objectContaining({ name: 'InvalidNumber' });
  const reference = expect.objectContaining({ name: 'InvalidReference' });
  for (const bad of [-1, NaN, Infinity, 0.5, 2 ** 32, 2 ** 32 + 1]) {
    expect(() => editor.layer(image, bad, 'add')).toThrow(invalid);
    expect(() => editor.rename(image, bad, 'Sky')).toThrow(invalid);
    expect(() => editor.begin(image, 0, bad, 'pencil', [0, 0], 1)).toThrow(invalid);
  }
  for (const bad of [1, 2 ** 32 - 1]) {
    expect(() => editor.layer(image, bad, 'up')).toThrow(reference);
    expect(() => editor.rename(image, bad, 'Sky')).toThrow(reference);
    expect(() => editor.begin(image, 0, bad, 'pencil', [0, 0], 1)).toThrow(reference);
  }
  for (const bad of [-1, NaN, Infinity, 0.5, 256, 2 ** 32 + 1]) {
    expect(() => editor.setColor(image, bad, 1, 2, 3, 4)).toThrow(invalid);
    expect(() => editor.setColor(image, 1, 1, 2, 3, bad)).toThrow(invalid);
    expect(() => editor.appendColor(image, bad, 2, 3, 4)).toThrow(invalid);
  }
  expect(() => editor.setColor(image, 0, 1, 2, 3, 4)).toThrow(expect.objectContaining({ name: 'InvalidPalette' }));
  expect(() => editor.setColor(image, 2, 1, 2, 3, 4)).toThrow(expect.objectContaining({ name: 'IndexOutsidePalette' }));
  expect(snapshot(editor, image)).toEqual(before);
  expect(editor.rgba(image, 0, 0, 0, 1, 1)).toEqual(new Uint8Array(4));
  editor.redo();
  expect(snapshot(editor, image).layers).toHaveLength(2);
});

it('REQ-004 floats a copied block beyond the image and redraws only changed pixels until one commit', () => {
  const e = releasing(projectWithImage('Test', 4, 1, PALETTE));
  const [image] = e.images();
  e.begin(image, 0, 0, 'pencil', [1, 0], 1);
  e.commit();
  e.takeDirty(image);
  e.selection(image, 0, 0, 'copy', [0, 0, 2, 1]);
  e.paste(image, 0, 0, -1, 0);
  expect(e.takeDirty(image)).toEqual(new Uint32Array([0, 0, 1, 1]));
  e.moveTo(2, 0);
  expect(e.takeDirty(image)).toEqual(new Uint32Array([0, 0, 4, 1]));
  expect(e.rgba(image, 0, 3, 0, 1, 1)).toEqual(PALETTE.slice(4));
  expect(e.revision()).toBe(1n);
  e.commit();
  expect(e.pick(image, 0, 3, 0)).toBe(1);
  e.undo();
  expect(e.pick(image, 0, 3, 0)).toBe(0);
});

it('REQ-004 transforms the full floating selection before clipping and restores both ends on undo', () => {
  const e = releasing(projectWithImage('Test', 4, 2, PALETTE));
  const [image] = e.images();
  e.begin(image, 0, 0, 'pencil', [0, 0], 1);
  e.commit();
  e.selection(image, 0, 0, 'float', [0, 0, 2, 1]);
  e.transform('flipX');
  e.moveTo(-1, 0);
  e.transform('rotateRight');
  expect(e.bounds()).toEqual(new Int32Array([-1, 0, 1, 2]));
  e.moveTo(3, 0);
  expect(e.rgba(image, 0, 3, 1, 1, 1)).toEqual(PALETTE.slice(4));
  e.transform('flipY');
  e.commit();
  expect([e.pick(image, 0, 0, 0), e.pick(image, 0, 3, 0)]).toEqual([0, 1]);
  e.undo();
  expect([e.pick(image, 0, 0, 0), e.pick(image, 0, 3, 0)]).toEqual([1, 0]);
});

it('REQ-004 moves and transforms only what floats, which a stroke does not and which ends on commit, cancel or undo', () => {
  const e = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = e.images();
  const float = () => e.selection(image, 0, 0, 'float', [0, 0, 1, 1]);
  const nothingFloats = () => {
    for (const ask of [() => e.bounds(), () => e.moveTo(1, 0), () => e.transform('flipX')])
      refused(ask, 'InvalidReference', /./);
  };
  nothingFloats();
  e.begin(image, 0, 0, 'pencil', [0, 0], 1);
  nothingFloats();
  e.commit();
  e.begin(image, 0, 0, 'fill', [1, 0], 1);
  nothingFloats();
  e.cancel();
  for (const end of [() => e.cancel(), () => e.undo(), () => e.commit(), () => e.leave()]) {
    float();
    expect(() => e.begin(image, 0, 0, 'pencil', [0, 0], 1)).toThrow(expect.objectContaining({ name: 'PreviewActive' }));
    expect(e.bounds()).toEqual(new Int32Array([0, 0, 1, 1]));
    end();
    nothingFloats();
  }
  expect([e.pick(image, 0, 0, 0), e.pick(image, 0, 1, 0), e.revision()]).toEqual([1, 0, 1n]);
});

it('REQ-004 preserves the clipboard and project when cut is rejected and replaces it on success', () => {
  const e = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = e.images();
  e.begin(image, 0, 0, 'pencil', [0, 0], 1);
  e.commit();
  e.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
  for (const [action, name] of [
    ['lock', 'LayerLocked'],
    ['visibility', 'LayerHidden'],
  ]) {
    e.layer(image, 0, action);
    e.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
    const before = snapshot(e, image);
    for (const op of ['cut', 'clear', 'float'])
      expect(() => e.selection(image, 0, 0, op, [1, 0, 1, 1])).toThrow(expect.objectContaining({ name }));
    expect(() => e.paste(image, 0, 0, 1, 0)).toThrow(expect.objectContaining({ name }));
    expect(snapshot(e, image)).toEqual(before);
    e.layer(image, 0, action);
  }
  e.paste(image, 0, 0, 1, 0);
  e.commit();
  expect(e.pick(image, 0, 1, 0)).toBe(1);
  e.selection(image, 0, 0, 'clear', [1, 0, 1, 1]);
  e.selection(image, 0, 0, 'cut', [0, 0, 1, 1]);
  expect(e.pick(image, 0, 0, 0)).toBe(0);
  e.paste(image, 0, 0, 1, 0);
  e.commit();
  expect(e.pick(image, 0, 1, 0)).toBe(1);
});

it('REQ-004 checks unsigned source rectangles and signed origins before replacing a preview', () => {
  const e = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = e.images();
  e.begin(image, 0, 0, 'pencil', [0, 0], 1);
  e.commit();
  e.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
  e.paste(image, 0, 0, 1, 0);
  const before = snapshot(e, image);
  for (const bad of [NaN, 0.5, -(2 ** 31) - 1, 2 ** 31, Infinity]) {
    expect(() => e.moveTo(bad, 0)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
    expect(() => e.paste(image, 0, 0, 0, bad)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  }
  for (const bad of [NaN, -1, 0.5, 2 ** 32]) {
    expect(() => e.selection(image, 0, 0, 'copy', [bad, 0, 1, 1])).toThrow(
      expect.objectContaining({ name: 'InvalidNumber' }),
    );
    expect(() => e.pick(image, 0, 0, bad)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  }
  expect(() => e.selection(image, 0, 0, 'copy', [0, 0, 0, 1])).toThrow(
    expect.objectContaining({ name: 'InvalidDimensions' }),
  );
  expect(() => e.selection(image, 0, 0, 'float', [1, 0, 2, 1])).toThrow(
    expect.objectContaining({ name: 'OutsideImage' }),
  );
  expect(snapshot(e, image)).toEqual(before);
  expect(e.bounds()).toEqual(new Int32Array([1, 0, 1, 1]));
  expect(e.rgba(image, 0, 1, 0, 1, 1)).toEqual(PALETTE.slice(4));
  e.moveTo(-(2 ** 31), 2 ** 31 - 1);
  e.cancel();
  expect(e.pick(image, 0, 1, 0)).toBe(0);
});

it('REQ-004 forgets what was copied when Undo takes away a color in it, even in a part that would be clipped', () => {
  const e = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = e.images();
  e.begin(image, 0, 0, 'pencil', [0, 0], 1);
  e.commit();
  e.appendColor(image, 1, 2, 3, 255);
  e.begin(image, 0, 0, 'pencil', [1, 0], 2);
  e.commit();
  e.selection(image, 0, 0, 'copy', [0, 0, 2, 1]);
  e.undo();
  e.undo();
  const before = snapshot(e, image);
  expect(before.copySize).toBeUndefined();
  expect(() => e.paste(image, 0, 0, 1, 0)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
  expect(snapshot(e, image)).toEqual(before);
  expect(e.rgba(image, 0, 1, 0, 1, 1)).toEqual(new Uint8Array(4));
});

function refusesToPaste(editor: WasmEditor, image: string) {
  expect(() => editor.paste(image, 0, 0, 0, 0)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
}

describe('REQ-031 deleting a color', () => {
  const SHADES = Uint8Array.of(0, 0, 0, 0, 10, 0, 0, 255, 20, 0, 0, 255, 30, 0, 0, 255, 40, 0, 0, 255);

  function painted(...colors: number[]) {
    const editor = releasing(projectWithImage('Test', 4, 1, SHADES));
    const [image] = editor.images();
    colors.forEach((color, x) => {
      editor.begin(image, 0, 0, 'pencil', [x, 0], color);
      editor.commit();
    });
    return { editor, image };
  }

  it('refuses one in use with where it is used, the transparent one and one that is not there', () => {
    const { editor, image } = painted(3);
    const before = snapshot(editor, image);
    for (const [index, name, message] of [
      [3, 'InvalidReference', /color 3 is used on "Layer 1", first in frame 1 of 1/],
      [0, 'InvalidPalette', /transparent/],
      [5, 'IndexOutsidePalette', /palette/],
      [1.5, 'InvalidNumber', /integer/],
    ] as const) {
      expect(() => editor.deleteColor(image, index)).toThrow(
        expect.objectContaining({ name, message: expect.stringMatching(message) }),
      );
    }
    expect(snapshot(editor, image)).toEqual(before);
  });

  it('keeps a copy of earlier colors only, through the deletion, Undo and Redo', () => {
    const { editor, image } = painted(1, 3);
    editor.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
    editor.appendColor(image, 50, 0, 0, 255);
    for (const step of [() => editor.deleteColor(image, 2), () => editor.undo(), () => editor.redo()]) {
      step();
      expect(snapshot(editor, image).copySize).toEqual({ width: 1, height: 1 });
    }
    editor.paste(image, 0, 0, 2, 0);
    expect([...editor.rgba(image, 0, 2, 0, 1, 1)]).toEqual([10, 0, 0, 255]);
  });

  it.each([
    ['the deleted color', 3],
    ['a color before it', 2],
  ])('forgets a copy with %s or a later one', (_, deleted) => {
    const { editor, image } = painted(1, 3);
    editor.selection(image, 0, 0, 'cut', [1, 0, 1, 1]);
    expect(snapshot(editor, image).copySize).toEqual({ width: 1, height: 1 });
    editor.deleteColor(image, deleted);
    expect(snapshot(editor, image).copySize).toBeUndefined();
    editor.appendColor(image, 1, 2, 3, 255);
    refusesToPaste(editor, image);
  });

  it.each([2, 4])('forgets a copy with color %i when Redo deletes that color again', (color) => {
    const { editor, image } = painted(color);
    editor.begin(image, 0, 0, 'eraser', [0, 0], 0);
    editor.commit();
    editor.deleteColor(image, color);
    editor.undo();
    editor.undo();
    editor.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
    editor.redo();
    editor.redo();
    editor.appendColor(image, 1, 2, 3, 255);
    refusesToPaste(editor, image);
  });

  it('forgets a copy with an added color when Undo takes the color away, before Undo brings back a deleted one', () => {
    const { editor, image } = painted();
    editor.deleteColor(image, 1);
    editor.appendColor(image, 1, 2, 3, 255);
    editor.begin(image, 0, 0, 'pencil', [0, 0], 4);
    editor.commit();
    editor.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
    for (let count = 0; count < 3; count++) editor.undo();
    refusesToPaste(editor, image);
  });

  it('tells the new number of a color', () => {
    const { editor, image } = painted(1);
    const followed = (...colors: number[]) => colors.map((color) => editor.followColor(color));
    editor.deleteColor(image, 2);
    expect(followed(0, 1, 2, 3, 4)).toEqual([0, 1, 2, 2, 3]);
    editor.undo();
    expect(followed(0, 1, 2, 3)).toEqual([0, 1, 3, 4]);
    editor.redo();
    expect(followed(0, 1, 2, 3, 4)).toEqual([0, 1, 2, 2, 3]);
    editor.undo();
    editor.undo();
    expect(followed(0, 1, 2, 3, 4)).toEqual([0, 1, 2, 3, 4]);
  });

  it('waits for floating pixels', () => {
    const { editor, image } = painted(1);
    editor.selection(image, 0, 0, 'float', [0, 0, 1, 1]);
    expect(() => editor.deleteColor(image, 2)).toThrow(expect.objectContaining({ name: 'PreviewActive' }));
  });
});

function callEdit(editor: WasmEditor, tool: string, args: object, item?: string) {
  const input = JSON.stringify({ ...args, expected_revision: revisionOf(editor) });
  const [isError, text] = editor.edit(tool, input, item);
  return { isError, answer: JSON.parse(text) };
}

describe('REQ-014 and REQ-028 edits called from outside', () => {
  const [LAYER] = TOWN[0].layers.map(({ id }) => id);
  const DOT = { layer: LAYER, x: 1, y: 0, rows: ['01'] };
  const dot = (x: string, expected: string) =>
    `{"layer":"${LAYER}","x":${x},"y":0,"rows":["00"],"expected_revision":"${expected}"}`;

  it('answers like the MCP server and leaves the changed area and one undo step', () => {
    const editor = town();
    expect(callEdit(editor, 'set_pixels', DOT, HERO)).toEqual({
      isError: false,
      answer: { revision: revisionOf(editor), can_undo: true, can_redo: false },
    });
    expect(editor.takeDirty(HERO)).toEqual(new Uint32Array([1, 0, 1, 1]));
    expect(callEdit(editor, 'undo', {}, HERO).answer).toMatchObject({ image_id: HERO, steps: 1, can_undo: false });
    expect(callEdit(editor, 'rename_project', { name: 'City' }).isError).toBe(false);
    expect(editor.name()).toBe('City');
  });

  it('joins the areas changed by every operation of a batch', () => {
    const editor = town();
    const operations = [0, 1].map((x) => ({ op: 'set_pixels', ...DOT, x, rows: [x ? '01' : '00'] }));
    expect(callEdit(editor, 'apply_operations', { operations }, HERO).isError).toBe(false);
    expect(editor.takeDirty(HERO)).toEqual(new Uint32Array([0, 0, 2, 1]));
  });

  it('refuses an outdated revision, what the page does not show and numbers like 2.0, and changes nothing', () => {
    const editor = town();
    callEdit(editor, 'set_pixels', DOT, HERO);
    editor.takeDirty(HERO);
    const revision = revisionOf(editor);
    const before = [editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()];
    for (const [tool, input, item, error] of [
      ['set_pixels', dot('1', 'ffffffff-0'), HERO, 'RevisionConflict'],
      ['set_pixels', dot('1', revision), TREE, 'NotOpenInPage'],
      ['set_pixels', dot('1', revision), undefined, 'NotOpenInPage'],
      ['undo', JSON.stringify({ expected_revision: revision }), TREE, 'NotOpenInPage'],
      ['undo', JSON.stringify({ expected_revision: revision }), undefined, 'NotOpenInPage'],
      ['set_pixels', dot('1', revision), VILLAGE, 'InvalidReference'],
      ['set_pixels', dot('1', revision), 'not an ID', 'InvalidReference'],
      ...[HERO, undefined].flatMap((shown) =>
        Object.entries({ delete_image: { image: TREE }, delete_map: { map: VILLAGE } }).flatMap(([deletion, target]) =>
          [undefined, false, true, 'yes'].map(
            (discard) =>
              [
                deletion,
                JSON.stringify({ ...target, discard_changes: discard, expected_revision: revision }),
                shown,
                discard === 'yes' ? 'InvalidInput' : 'NotOpenInPage',
              ] as const,
          ),
        ),
      ),
      ['set_pixels', dot('1.0', revision), HERO, 'InvalidInput'],
      ['set_pixels', JSON.stringify(DOT), HERO, 'InvalidInput'],
      ['set_pixels', '[', HERO, 'InvalidInput'],
      ['save_project', JSON.stringify({ expected_revision: revision }), HERO, 'InvalidInput'],
    ] as const) {
      const [isError, text] = editor.edit(tool, input, item);
      expect([isError, JSON.parse(text)]).toEqual([
        true,
        expect.objectContaining({ error, message: expect.any(String), revision }),
      ]);
      expect([editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()]).toEqual(before);
    }
    expect(editor.takeDirty(HERO)).toHaveLength(0);
  });

  it.each([
    { left: 'an area to repaint', repaint: [0, 0, 2, 1] },
    { left: 'nothing to repaint', repaint: [] },
  ])('leaves everything as it was when a batch is refused halfway, with $left', ({ repaint }) => {
    const colors = Uint8Array.of(0, 0, 0, 0, 10, 0, 0, 255, 20, 0, 0, 255, 30, 0, 0, 255);
    const editor = releasing(projectWithImage('Test', 2, 1, colors));
    const [image] = editor.images();
    editor.begin(image, 0, 0, 'pencil', [0, 0], 1);
    editor.commit();
    editor.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
    editor.begin(image, 0, 0, 'eraser', [0, 0], 0);
    editor.commit();
    editor.deleteColor(image, 2);
    editor.undo();
    if (repaint.length === 0) editor.takeDirty(image);
    const state = () => [
      editor.json(),
      editor.revision(),
      editor.canUndo(),
      editor.canRedo(),
      [0, 1, 2, 3].map((color) => editor.followColor(color)),
    ];
    const before = state();
    expect(before.slice(2)).toEqual([true, true, [0, 1, 3, 4]]);
    const { layers } = JSON.parse(editor.read('get_project', '{}')[1]).images[0];
    const operations = [
      { op: 'delete_color', index: 1 },
      { op: 'set_pixels', layer: layers[0].id, x: 1, y: 0, rows: ['01'] },
      { op: 'rename_project', name: 'City' },
    ];
    expect(callEdit(editor, 'apply_operations', { operations }, image)).toEqual({
      isError: true,
      answer: expect.objectContaining({ error: 'NotOpenInPage', operation: 2, revision: revisionOf(editor) }),
    });
    expect(state()).toEqual(before);
    expect([...editor.takeDirty(image)]).toEqual(repaint);
    editor.paste(image, 0, 0, 1, 0);
    expect(editor.rgba(image, 0, 1, 0, 1, 1)).toEqual(new Uint8Array([10, 0, 0, 255]));
  });

  it('keeps floating pixels when it refuses an undo, and they can still be placed', () => {
    const editor = town();
    callEdit(editor, 'set_pixels', DOT, HERO);
    editor.selection(HERO, 0, 0, 'float', [0, 0, 1, 1]);
    editor.moveTo(1, 0);
    const shown = editor.rgba(HERO, 0, 0, 0, 2, 1);
    expect(callEdit(editor, 'undo', { steps: 2 }, HERO)).toMatchObject({
      isError: true,
      answer: { error: 'PreviewActive', message: expect.stringContaining('get_project') },
    });
    expect(editor.rgba(HERO, 0, 0, 0, 2, 1)).toEqual(shown);
    editor.commit();
    expect(editor.revision()).toBe(2n);
  });

  it('REQ-031 tells the new number of a color after several palette changes and forgets a copy that uses a moved one', () => {
    const colors = Uint8Array.from({ length: 1024 }, (_, index) => (index < 4 ? 0 : index % 251));
    const editor = releasing(projectWithImage('Full', 2, 1, colors));
    const [image] = editor.images();
    editor.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
    const operations = [
      { op: 'delete_color', index: 255 },
      { op: 'delete_color', index: 9 },
      { op: 'delete_color', index: 3 },
      { op: 'add_color', rgba: '#010203FF' },
    ];
    const followed = () => [2, 3, 4, 9, 10, 254].map((color) => editor.followColor(color));
    expect(callEdit(editor, 'apply_operations', { operations }, image).isError).toBe(false);
    expect(followed()).toEqual([2, 3, 3, 8, 8, 252]);
    expect([2, 3, 4, 9, 10, 254, 255].map((color) => editor.keepsColor(color))).toEqual([
      true,
      false,
      true,
      false,
      true,
      true,
      false,
    ]);
    callEdit(editor, 'undo', { steps: 3 }, image);
    expect(followed()).toEqual([2, 4, 5, 11, 12, 255]);
    editor.paste(image, 0, 0, 1, 0);
    editor.cancel();
    callEdit(editor, 'add_color', { rgba: '#010203FF' }, image);
    editor.begin(image, 0, 0, 'pencil', [0, 0], 255);
    editor.commit();
    editor.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
    editor.begin(image, 0, 0, 'eraser', [0, 0], 0);
    editor.commit();
    const replaced = [{ op: 'delete_color', index: 255 }, operations[3]];
    callEdit(editor, 'apply_operations', { operations: replaced }, image);
    expect(editor.followColor(255)).toBe(255);
    refusesToPaste(editor, image);
  });
});

it('REQ-006 and REQ-027 reopen only valid UTF-8 JSON v5 without history and check size before reading', () => {
  const e = releasing(projectWithImage('空', 3, 1, PALETTE));
  const [image] = e.images();
  e.begin(image, 0, 0, 'pencil', [2, 0], 1);
  e.commit();
  const bytes = e.json();
  const reopened = releasing(WasmEditor.openJson(bytes));
  expect([reopened.name(), reopened.width(image), reopened.height(image), reopened.canUndo()]).toEqual([
    '空',
    3,
    1,
    false,
  ]);
  expect(reopened.json()).toEqual(bytes);
  expect(() => WasmEditor.openJson(new TextEncoder().encode('{"schema_version":3}'))).toThrow(
    expect.objectContaining({ name: 'UnsupportedFormat', message: expect.stringContaining('schema_version 5') }),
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
  const e = releasing(projectWithImage('Scene', 3, 1, colors));
  const [image] = e.images();
  e.begin(image, 0, 0, 'fill', [0, 0], 1);
  e.commit();
  e.layer(image, 0, 'add');
  e.begin(image, 0, 1, 'pencil', [2, 0], 2);
  e.commit();
  const exported = () => {
    const picture = releasing(WasmEditor.importPng('sprite', e.png(image, 0)).intoEditor());
    const [only] = picture.images();
    return [picture.width(only), picture.height(only), picture.rgba(only, 0, 0, 0, 3, 1).toHex()];
  };
  expect(exported()).toEqual([3, 1, '0000ffff0000ffff80007fff']);
  e.layer(image, 1, 'visibility');
  expect(exported()).toEqual([3, 1, '0000ffff'.repeat(3)]);
});
it('REQ-006 and REQ-025 round-trip boundary sizes and export the last pixel', () => {
  for (const [width, height] of [
    [1, 1],
    [1024, 1],
    [1024, 1024],
  ]) {
    const e = releasing(projectWithImage('Scene', width, height, PALETTE));
    const [image] = e.images();
    e.begin(image, 0, 0, 'pencil', [width - 1, height - 1], 1);
    e.commit();
    const copy = releasing(WasmEditor.openJson(e.json()));
    expect(copy.pick(image, 0, width - 1, height - 1)).toBe(1);
    expect(sizeInHeader(copy.png(image, 0))).toEqual([width, height]);
  }
});

it('REQ-011 serializes only committed pixels during a stroke and a floating move without disturbing either preview', () => {
  const e = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = e.images();
  const empty = e.json();
  e.begin(image, 0, 0, 'pencil', [0, 0], 1);
  expect(e.json()).toEqual(empty);
  expect(e.revision()).toBe(0n);
  e.commit();
  const drawn = e.json();
  expect(drawn).not.toEqual(empty);
  e.selection(image, 0, 0, 'float', [0, 0, 1, 1]);
  e.moveTo(1, 0);
  expect(e.json()).toEqual(drawn);
  expect(e.revision()).toBe(1n);
  e.commit();
  expect(e.pick(image, 0, 1, 0)).toBe(1);
});
it('REQ-027 checks PNG lengths before Wasm integer conversion and before decoding', () => {
  const limit = 16 * 1024 * 1024;
  WasmEditor.checkPngSize(limit);
  for (const size of [-1, NaN, 0.5, limit + 1, 2 ** 32]) {
    expect(() => WasmEditor.checkPngSize(size)).toThrow();
  }
  expect(() => WasmEditor.importPng('sprite', new Uint8Array(limit + 1))).toThrow(/too large/);
});

it('REQ-017 lists the persisted frame IDs in display order', () => {
  const editor = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = editor.images();
  const ids = snapshot(editor, image).frames;
  expect(ids).toHaveLength(1);
  expect(ids[0]).toMatch(/^[0-9a-f-]{36}$/);
  expect(snapshot(releasing(WasmEditor.openJson(editor.json())), image).frames).toEqual(ids);
});

it('REQ-017 refuses a missing frame on every pixel path without changing the project', () => {
  const e = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = e.images();
  const before = e.json();
  const missing = expect.objectContaining({ name: 'InvalidReference' });
  expect(() => e.selection(image, 0, 0, 'copy', new Float64Array(3))).toThrow(
    expect.objectContaining({ name: 'InvalidDimensions' }),
  );
  expect(() => e.png(image, 1)).toThrow(missing);
  expect(() => e.pick(image, 1, 0, 0)).toThrow(missing);
  expect(() => e.rgba(image, 1, 0, 0, 1, 1)).toThrow(missing);
  expect(() => e.begin(image, 1, 0, 'pencil', [0, 0], 1)).toThrow(missing);
  e.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
  for (const op of ['float', 'clear', 'copy', 'cut'])
    expect(() => e.selection(image, 1, 0, op, [0, 0, 1, 1])).toThrow(missing);
  expect(() => e.paste(image, 1, 0, 0, 0)).toThrow(missing);
  expect(() => e.png(image, 0.5)).toThrow(expect.objectContaining({ name: 'InvalidNumber' }));
  expect(e.json()).toEqual(before);
});

it('REQ-017 draws, saves and undoes only the requested frame of a project with several', () => {
  const source = releasing(projectWithImage('Walk', 2, 1, PALETTE));
  const project = JSON.parse(new TextDecoder().decode(source.json()));
  const [walk] = project.images;
  const [first] = walk.frames;
  const second = { ...first, id: '00000000-0000-4000-8000-000000000002', duration_ms: 80 };
  walk.frames = [first, second];
  walk.ranges = [{ name: 'walk', from: first.id, to: second.id }];
  const editor = releasing(WasmEditor.openJson(new TextEncoder().encode(JSON.stringify(project))));
  const [image] = editor.images();
  const saved = () => JSON.parse(new TextDecoder().decode(editor.json())).images[0];
  expect(saved()).toEqual(walk);
  editor.begin(image, 1, 0, 'pencil', [1, 0], 1);
  expect(editor.rgba(image, 1, 1, 0, 1, 1)).toEqual(PALETTE.slice(4));
  expect(editor.frameRgba(image, 1)).toEqual(new Uint8Array(8));
  editor.commit();
  expect(editor.frameRgba(image, 1).slice(4)).toEqual(PALETTE.slice(4));
  expect(editor.frameRgba(image, 0)).toEqual(new Uint8Array(8));
  const drawn = { ...second, cels: [{ ...first.cels[0], pixels: '0001' }] };
  expect(saved()).toEqual({ ...walk, frames: [first, drawn] });
  expect(editor.undo()).toBe(1);
  expect(saved()).toEqual(walk);
});

it('REQ-017 adds, duplicates and deletes frames, one undo each, and says why a deletion is refused', () => {
  const editor = releasing(projectWithImage('Walk', 2, 1, PALETTE));
  const [image] = editor.images();
  const [first] = editor.frames(image);
  editor.begin(image, 0, 0, 'pencil', [0, 0], 1);
  editor.commit();
  editor.frame(first, 'duplicateFrame');
  editor.frame(first, 'addFrame');
  const pixels = () =>
    editor.frames(image).map((_, index) => [...editor.frameRgba(image, index)].filter((_value, i) => i % 4 === 3));
  expect(editor.frames(image)[0]).toBe(first);
  expect(pixels()).toEqual([
    [255, 0],
    [0, 0],
    [255, 0],
  ]);
  editor.begin(image, 2, 0, 'pencil', [1, 0], 1);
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
  editor.layer(image, 0, 'lock');
  const before = [editor.json(), editor.revision()];
  expect(() => editor.frame(first, 'deleteFrame')).toThrow(
    expect.objectContaining({ name: 'LayerLocked', message: expect.stringContaining('"Layer 1"') }),
  );
  const missing = expect.objectContaining({ name: 'InvalidReference' });
  for (const id of ['frame-1', '00000000-0000-4000-8000-000000000009'])
    expect(() => editor.frame(id, 'addFrame')).toThrow(missing);
  expect([editor.json(), editor.revision()]).toEqual(before);
});

it('REQ-017 puts a copy flipped left to right after a frame, a locked and hidden layer too, in one undo', () => {
  const editor = town();
  editor.layer(TREE, 0, 'lock');
  editor.layer(TREE, 0, 'visibility');
  const before = savedImages(editor)[1];
  editor.frame(TREE_LAST_FRAME, 'duplicateFlippedFrame');
  const [trunk, leaves] = before.frames[1].cels;
  const cels = [{ ...trunk, pixels: '000000020000' }, leaves];
  const copy = { id: expect.any(String), duration_ms: 70, cels };
  expect(savedImages(editor)[1]).toEqual({ ...before, frames: [...before.frames, copy] });
  editor.undo();
  expect(savedImages(editor)[1]).toEqual(before);
});

it('REQ-017 moves a frame and changes its time through the core, one undo each', () => {
  const editor = releasing(projectWithImage('Walk', 1, 1, PALETTE));
  const [image] = editor.images();
  const [first] = editor.frames(image);
  editor.frame(first, 'addFrame');
  const [, second] = editor.frames(image);
  const listed = () => [editor.frames(image), [...editor.durations(image)]];
  editor.setDuration(first, first, 80);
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
    expect(() => editor.setDuration(first, first, milliseconds)).toThrow(
      expect.objectContaining({ name: 'InvalidInput', message: expect.stringContaining('from 1 to 60000') }),
    );
  const missing = expect.objectContaining({ name: 'InvalidReference' });
  expect(() => editor.frame(first, 'moveFrameLeft')).toThrow(missing);
  expect(() => editor.frame(second, 'moveFrameRight')).toThrow(missing);
  editor.setDuration(first, first, 80);
  expect([editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()]).toEqual(before);
});

it('REQ-017 gives every frame between two of an image one time, in one undo', () => {
  const editor = releasing(projectWithImage('Walk', 1, 1, PALETTE));
  const [image] = editor.images();
  for (let count = 1; count < 4; count++) editor.frame(editor.frames(image)[0], 'addFrame');
  const [, second, third] = editor.frames(image);
  editor.setDuration(second, third, 250);
  expect([...editor.durations(image)]).toEqual([100, 250, 250, 100]);
  editor.undo();
  expect([...editor.durations(image)]).toEqual([100, 100, 100, 100]);
  expect(() => editor.setDuration(second, image, 250)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
});

it('REQ-017 adds, changes and deletes a named range by frame ID and lists it, one undo each', () => {
  const editor = releasing(projectWithImage('Walk', 1, 1, PALETTE));
  const [image] = editor.images();
  const [first] = editor.frames(image);
  editor.frame(first, 'addFrame');
  const [, second] = editor.frames(image);
  const listed = () => snapshot(editor, image).ranges;
  expect(listed()).toEqual([]);
  editor.setRange(undefined, '歩く', first, second);
  editor.setRange(undefined, 'stand', first, first);
  editor.setRange('歩く', 'walk', second, second);
  const stand = { name: 'stand', from: first, to: first };
  expect(listed()).toEqual([{ name: 'walk', from: second, to: second }, stand]);
  editor.deleteRange(image, 'walk');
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
  expect(() => editor.deleteRange(image, 'walk')).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
  editor.setRange('stand', 'stand', first, first);
  expect([editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()]).toEqual(before);
});

it('REQ-017 answers the frame shown at a time of playback, dropping parts of a millisecond, and changes nothing', () => {
  const editor = releasing(projectWithImage('Walk', 1, 1, PALETTE));
  const [image] = editor.images();
  const [first] = editor.frames(image);
  editor.frame(first, 'addFrame');
  const [, second] = editor.frames(image);
  editor.setDuration(first, first, 120);
  editor.setDuration(second, second, 80);
  editor.setRange(undefined, 'stand', second, second);
  editor.undo();
  editor.redo();
  const before = [editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()];
  expect(
    [0, 119.99, 120, 199.9, 200, 1e15 + 119].map((elapsedMs) => editor.frameAt(image, undefined, elapsedMs)),
  ).toEqual([0, 0, 1, 1, 0, 0]);
  expect([0, 80, 12_345.6].map((elapsedMs) => editor.frameAt(image, 'stand', elapsedMs))).toEqual([1, 1, 1]);
  expect(() => editor.frameAt(image, 'walk', 0)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
  expect([editor.json(), editor.revision(), editor.canUndo(), editor.canRedo()]).toEqual(before);
});

it('REQ-018 arranges every frame by the core and refuses columns with its reason', () => {
  const editor = releasing(projectWithImage('Walk', 2, 1, PALETTE));
  const [image] = editor.images();
  editor.begin(image, 0, 0, 'pencil', [1, 0], 1);
  editor.commit();
  editor.frame(editor.frames(image)[0], 'duplicateFrame');
  editor.frame(editor.frames(image)[1], 'addFrame');
  const revision = editor.revision();
  expect([...editor.sheetLayout(image)]).toEqual([3, 1, 6, 1]);
  expect([...editor.sheetLayout(image, 2)]).toEqual([2, 2, 4, 2]);
  const dot = [51, 68, 85, 255];
  const clear = [0, 0, 0, 0];
  expect([...editor.sheetRgba(image, 2)]).toEqual([clear, dot, clear, dot, clear, clear, clear, clear].flat());
  const [png, json] = editor.sheetFiles(image, 2, 'sheet.png');
  expect(sizeInHeader(png)).toEqual([4, 2]);
  expect(JSON.parse(json).meta).toMatchObject({ image: 'sheet.png', size: { w: 4, h: 2 } });
  for (const bad of [0, 4, -1, 1.5, Number.NaN, 2 ** 32 + 1]) {
    const refusal = expect.objectContaining({ name: 'InvalidInput', message: expect.stringContaining('from 1 to 3') });
    expect(() => editor.sheetLayout(image, bad)).toThrow(refusal);
    expect(() => editor.sheetRgba(image, bad)).toThrow(refusal);
    expect(() => editor.sheetFiles(image, bad, 'sheet.png')).toThrow(refusal);
  }
  expect(editor.revision()).toBe(revision);
});

function town() {
  return releasing(WasmEditor.openJson(new TextEncoder().encode(TOWN_PROJECT)));
}

function savedImages(editor: WasmEditor) {
  return JSON.parse(new TextDecoder().decode(editor.json())).images;
}

it('REQ-032 reads and exports each image by its ID', () => {
  const editor = town();
  expect(editor.images()).toEqual([HERO, TREE]);
  expect([HERO, TREE].map((image) => [editor.width(image), editor.height(image)])).toEqual([
    [2, 1],
    [3, 2],
  ]);
  expect(snapshot(editor, TREE)).toMatchObject({
    colors: ['00000000', '445566ff', '778899ff'],
    frames: [TREE_FRAME, TREE_LAST_FRAME],
    durationsMs: new Uint32Array([50, 70]),
    layers: [{ name: 'Trunk' }, { name: 'Leaves' }],
    ranges: TOWN[1].ranges,
  });
  expect(snapshot(editor, HERO)).toMatchObject({ frames: [TOWN[0].frames[0].id], layers: [{ name: 'Body' }] });
  expect(editor.pick(TREE, 1, 2, 1)).toBe(2);
  expect(editor.rgba(TREE, 0, 1, 0, 1, 1).toHex()).toBe('778899ff');
  expect(editor.frameRgba(TREE, 1).toHex()).toBe('00000000'.repeat(5) + '778899ff');
  expect(editor.frameRgba(HERO, 0).toHex()).toBe('112233ff00000000');
  expect(sizeInHeader(editor.png(TREE, 1))).toEqual([3, 2]);
  expect([...editor.sheetLayout(TREE)]).toEqual([2, 1, 6, 2]);
  expect(editor.sheetRgba(TREE, 1)).toHaveLength(3 * 4 * 4);
  const [png, json] = editor.sheetFiles(TREE, 1, 'sheet.png');
  expect(sizeInHeader(png)).toEqual([3, 4]);
  expect(JSON.parse(json).frames).toHaveLength(2);
  expect([
    editor.frameAt(TREE, undefined, 60),
    editor.frameAt(TREE, 'same', 0),
    editor.frameAt(HERO, 'same', 0),
  ]).toEqual([1, 1, 0]);
});

it.each([
  ['a drawing', (editor) => editor.begin(TREE, 1, 1, 'pencil', [2, 1], 2)],
  [
    'a dragged line',
    (editor) => {
      editor.begin(TREE, 0, 0, 'line', [0, 0], 1);
      editor.drag(2, 1);
    },
  ],
  ['a renamed layer', (editor) => editor.rename(TREE, 1, 'Crown')],
  ['an added layer', (editor) => editor.layer(TREE, 1, 'add')],
  ['a deleted layer', (editor) => editor.layer(TREE, 1, 'delete')],
  ['a moved layer', (editor) => editor.layer(TREE, 0, 'up')],
  ['a hidden layer', (editor) => editor.layer(TREE, 1, 'visibility')],
  ['a locked layer', (editor) => editor.layer(TREE, 1, 'lock')],
  ['a changed color', (editor) => editor.setColor(TREE, 2, 1, 2, 3, 4)],
  ['an added color', (editor) => editor.appendColor(TREE, 1, 2, 3, 4)],
  ['an added frame', (editor) => editor.frame(TREE_FRAME, 'addFrame')],
  ['a copied frame', (editor) => editor.frame(TREE_FRAME, 'duplicateFrame')],
  ['a flipped copy of a frame', (editor) => editor.frame(TREE_FRAME, 'duplicateFlippedFrame')],
  ['a deleted frame', (editor) => editor.frame(TREE_FRAME, 'deleteFrame')],
  ['a moved frame', (editor) => editor.frame(TREE_FRAME, 'moveFrameRight')],
  ['a frame time', (editor) => editor.setDuration(TREE_LAST_FRAME, TREE_LAST_FRAME, 90)],
  ['an added range', (editor) => editor.setRange(undefined, 'sway', TREE_FRAME, TREE_LAST_FRAME)],
  ['a range deleted by a name both images have', (editor) => editor.deleteRange(TREE, 'same')],
  ['a cut', (editor) => editor.selection(TREE, 0, 0, 'cut', [1, 0, 1, 1])],
  ['a cleared area', (editor) => editor.selection(TREE, 0, 0, 'clear', [1, 0, 1, 1])],
  [
    'a moved area',
    (editor) => {
      editor.selection(TREE, 0, 0, 'float', [1, 0, 1, 1]);
      editor.moveTo(2, 1);
      editor.transform('flipX');
    },
  ],
  [
    'a paste',
    (editor) => {
      editor.selection(TREE, 0, 0, 'copy', [1, 0, 1, 1]);
      editor.paste(TREE, 1, 1, 0, 0);
    },
  ],
] satisfies [string, (editor: WasmEditor) => void][])(
  'REQ-032 changes only the image named with %s, and one undo restores it',
  (_what, edit) => {
    const editor = town();
    edit(editor);
    editor.commit();
    const [hero, tree] = savedImages(editor);
    expect(hero).toEqual(TOWN[0]);
    expect(tree).not.toEqual(TOWN[1]);
    editor.undo();
    expect(savedImages(editor)).toEqual(TOWN);
    expect(editor.canUndo()).toBe(false);
  },
);

it('REQ-032 hands out the area to redraw only for the image it is in', () => {
  const editor = town();
  editor.begin(TREE, 0, 0, 'pencil', [2, 1], 1);
  expect([...editor.takeDirty(TREE)]).toEqual([2, 1, 1, 1]);
  editor.commit();
  editor.undo();
  expect([...editor.takeDirty(HERO)]).toEqual([]);
  editor.redo();
  expect([...editor.takeDirty(TREE)]).toEqual([2, 1, 1, 1]);
});

it('REQ-032 refuses to paste into another image what was copied from one', () => {
  const editor = town();
  editor.selection(HERO, 0, 0, 'copy', [0, 0, 1, 1]);
  expect(() => editor.paste(TREE, 0, 0, 0, 0)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
  editor.commit();
  expect(savedImages(editor)).toEqual(TOWN);
});

it.each(['00000000-0000-4000-8000-000000000009', 'image-1', ''])(
  'REQ-032 refuses the absent image "%s" on every path without changing the project',
  (absent) => {
    const editor = town();
    const refusal = expect.objectContaining({ name: 'InvalidReference' });
    for (const use of [
      () => editor.width(absent),
      () => editor.height(absent),
      () => snapshot(editor, absent),
      () => editor.png(absent, 0),
      () => editor.sheetLayout(absent),
      () => editor.frameRgba(absent, 0),
      () => editor.rgba(absent, 0, 0, 0, 1, 1),
      () => editor.pick(absent, 0, 0, 0),
      () => editor.frameAt(absent, undefined, 0),
      () => editor.begin(absent, 0, 0, 'pencil', [0, 0], 1),
      () => editor.selection(absent, 0, 0, 'copy', [0, 0, 1, 1]),
      () => editor.paste(absent, 0, 0, 0, 0),
      () => editor.rename(absent, 0, 'Sky'),
      () => editor.layer(absent, 0, 'add'),
      () => editor.setColor(absent, 1, 1, 2, 3, 4),
      () => editor.appendColor(absent, 1, 2, 3, 4),
      () => editor.deleteRange(absent, 'same'),
      () => editor.takeDirty(absent),
      () => editor.beginOnMap(absent, 0, 'pencil', [0, 0], TREE, [0, 0, 1, 1]),
      () => editor.pickTile(absent, 0, 0),
      () => editor.itemName(absent),
      () => editor.renameItem(absent, 'Sky'),
      () => editor.checkDeletion(absent),
      () => editor.deleteItem(absent),
    ])
      expect(use).toThrow(refusal);
    expect([savedImages(editor), editor.revision()]).toEqual([TOWN, 0n]);
  },
);

it('REQ-032 and REQ-033 settle a floating selection of the second image when it is left', () => {
  const editor = town();
  editor.selection(TREE, 1, 0, 'float', [2, 1, 1, 1]);
  editor.moveTo(0, 0);
  editor.leave();
  const [hero, tree] = savedImages(editor);
  expect(hero).toEqual(TOWN[0]);
  expect(tree.frames[1].cels[0].pixels).toBe('020000000000');
  expect([editor.canUndo(), editor.canRedo()]).toEqual([false, false]);
});

it('REQ-033 forgets what was copied when the image is left', () => {
  const editor = releasing(projectWithImage('Test', 2, 1, PALETTE));
  const [image] = editor.images();
  editor.selection(image, 0, 0, 'copy', [0, 0, 1, 1]);
  editor.leave();
  expect(() => editor.paste(image, 0, 0, 1, 0)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
});

it.each([
  ['nothing unfinished', () => {}, [1, 0, 0, 0], 0n],
  [
    'an unfinished stroke',
    (editor: WasmEditor, image: string) => editor.begin(image, 0, 0, 'pencil', [2, 0], 1),
    [1, 0, 0, 0],
    0n,
  ],
  [
    'a floating selection',
    (editor: WasmEditor, image: string) => {
      editor.selection(image, 0, 0, 'float', [0, 0, 1, 1]);
      editor.moveTo(3, 0);
    },
    [0, 0, 0, 1],
    1n,
  ],
] as const)('REQ-033 leaves the image with %s settled, without history', (_what, start, expected, raised) => {
  const editor = releasing(projectWithImage('Test', 4, 1, PALETTE));
  const [image] = editor.images();
  for (const x of [0, 1]) {
    editor.begin(image, 0, 0, 'pencil', [x, 0], 1);
    editor.commit();
  }
  editor.undo();
  const drawn = editor.revision();
  start(editor, image);
  editor.leave();
  const alphas = [...editor.frameRgba(image, 0)]
    .filter((_, index) => index % 4 === 3)
    .map((alpha) => Number(alpha > 0));
  expect(alphas).toEqual(expected);
  expect(editor.revision() - drawn).toBe(raised);
  expect([editor.canUndo(), editor.canRedo()]).toEqual([false, false]);
  editor.layer(image, 0, 'lock');
  editor.leave();
  expect([editor.canUndo(), editor.revision()]).toEqual([false, drawn + raised + 1n]);
});

it('REQ-032 lists the images in order and adds, renames and deletes one, each as one revision without undo', () => {
  const editor = town();
  const listed = () =>
    listImages(editor).map(({ name, width, height, frameCount }) => [name, width, height, frameCount]);
  const changed = (change: () => void) => {
    editor.setColor(HERO, 1, 1, 2, 3, 255);
    const before = editor.revision();
    change();
    return [editor.revision() - before, editor.canUndo()];
  };
  const [hero, tree] = [
    ['Hero', 2, 1, 1],
    ['Tree', 3, 2, 2],
  ];
  expect(listed()).toEqual([hero, tree]);
  expect(listImages(editor).map(({ id }) => id)).toEqual([HERO, TREE]);
  expect(changed(() => editor.addImage('House', 4, 5, PALETTE))).toEqual([1n, false]);
  expect(listed()).toEqual([hero, tree, ['House', 4, 5, 1]]);
  expect(editor.colors(editor.images()[2])).toEqual(PALETTE);
  editor.setColor(HERO, 1, 0, 0, 0, 255);
  expect(changed(() => editor.renameItem(TREE, 'Oak'))).toEqual([1n, false]);
  editor.setColor(HERO, 1, 0, 0, 0, 255);
  expect(changed(() => editor.deleteItem(TREE))).toEqual([1n, false]);
  expect(listed()).toEqual([hero, ['House', 4, 5, 1]]);
});

it('REQ-024 adds the image of a decoded PNG to a project, or refuses it and keeps both', () => {
  const editor = town();
  const source = releasing(projectWithImage('', 2, 1, PALETTE));
  const [picture] = source.images();
  source.begin(picture, 0, 0, 'pencil', [1, 0], 1);
  source.commit();
  const imported = releasing(WasmEditor.importPng('House', source.png(picture, 0)).intoEditor());
  editor.setColor(HERO, 1, 1, 2, 3, 255);
  editor.undo();
  const [heroAndTree, revision] = [savedImages(editor), editor.revision()];
  editor.addFirstImageOf(imported);
  expect([editor.revision() - revision, editor.canUndo(), editor.canRedo()]).toEqual([1n, false, false]);
  expect(savedImages(editor)).toEqual([...heroAndTree, ...savedImages(imported)]);
  expect(listImages(editor)[2]).toMatchObject({ name: 'House', width: 2, height: 1, frameCount: 1 });

  while (editor.images().length < 64) editor.addImage('More', 1, 1, PALETTE);
  const [full, last] = [savedImages(editor), editor.revision()];
  const another = releasing(WasmEditor.importPng('House', source.png(picture, 0)).intoEditor());
  refused(() => editor.addFirstImageOf(another), 'ResourceLimit', /at most 64 images; delete one first/);
  expect([savedImages(editor), editor.revision(), another.name()]).toEqual([full, last, 'House']);
});

function refused(change: () => void, name: string, message: RegExp) {
  expect(change).toThrow(expect.objectContaining({ name, message: expect.stringMatching(message) }));
}

it('REQ-032 refuses a bad image, name or deletion with the reason of the core and changes nothing', () => {
  const editor = town();
  refused(() => editor.addImage(' ', 1, 1, PALETTE), 'InvalidLayerName', /image name/);
  refused(() => editor.addImage('A', 1.5, 1, PALETTE), 'InvalidNumber', /integer/);
  refused(() => editor.addImage('A', 1, 1, new Uint8Array(3)), 'InvalidPalette', /palette/);
  refused(() => editor.renameItem(TREE, ''), 'InvalidLayerName', /image name/);
  editor.checkDeletion(TREE);
  expect([savedImages(editor), editor.revision()]).toEqual([TOWN, 0n]);
  editor.layer(TREE, 1, 'lock');
  const locked = [editor.revision(), editor.canUndo()];
  for (const ask of [() => editor.checkDeletion(TREE), () => editor.deleteItem(TREE)])
    refused(ask, 'LayerLocked', /locked \("?Leaves/);
  expect([editor.revision(), editor.canUndo()]).toEqual(locked);
  editor.deleteItem(HERO);
  for (const ask of [() => editor.checkDeletion(TREE), () => editor.deleteItem(TREE)])
    refused(ask, 'LayerLocked', /locked \("?Leaves/);
  editor.layer(TREE, 1, 'lock');
  editor.checkDeletion(TREE);
  editor.deleteItem(TREE);
  expect(editor.images()).toEqual([]);
});

it('REQ-019 and REQ-020 cut an image into tiles and manage maps, each as one revision without undo', () => {
  const editor = town();
  const changed = (change: () => void) => {
    editor.setColor(HERO, 1, 1, 2, Number(editor.revision() % 100n), 255);
    const before = editor.revision();
    change();
    return [editor.revision() - before, editor.canUndo()];
  };
  expect([[...editor.tiles(TREE)], [...editor.tileGrid(TREE, 2, 1)], editor.maps()]).toEqual([[], [1, 2], []]);
  expect(changed(() => editor.setTileSize(TREE, 2, 1))).toEqual([1n, false]);
  expect(changed(() => editor.setTileSize(HERO, 1, 1))).toEqual([1n, false]);
  expect([[...editor.tiles(TREE)], [...editor.tiles(HERO)]]).toEqual([
    [1, 2, 1],
    [3, 1, 1],
  ]);
  expect(changed(() => editor.setTileSize(HERO))).toEqual([1n, false]);
  expect([...editor.tiles(HERO)]).toEqual([]);
  expect(changed(() => editor.addMap('Town', 3, 4, 2, 1))).toEqual([1n, false]);
  const [map] = editor.maps();
  expect([[...editor.mapSize(map)], editor.itemName(map)]).toEqual([[3, 4, 2, 1], 'Town']);
  expect(listMaps(editor)).toMatchObject([{ id: map, name: 'Town', width: 6, height: 4 }]);
  expect(changed(() => editor.renameItem(map, 'City'))).toEqual([1n, false]);
  expect([editor.itemName(map), listImages(editor).map(({ name }) => name)]).toEqual(['City', ['Hero', 'Tree']]);
  editor.checkDeletion(map);
  expect(changed(() => editor.deleteItem(map))).toEqual([1n, false]);
  expect([editor.maps(), editor.images()]).toEqual([[], [HERO, TREE]]);
});

it('REQ-019 and REQ-020 refuse bad tiles and maps with the reason of the core and change nothing', () => {
  const editor = releasing(WasmEditor.openJson(new TextEncoder().encode(TOWN_WITH_MAP)));
  const [map] = editor.maps();
  const absent = '00000000-0000-4000-8000-000000000999';
  refused(() => editor.tileGrid(TREE, 4, 1), 'InvalidDimensions', /at most 3 × 2 pixels/);
  refused(() => editor.setTileSize(TREE, 1.5, 1), 'InvalidNumber', /integer/);
  refused(() => editor.setTileSize(TREE), 'InvalidReference', /is used on map Village/);
  for (const ask of [
    (width: number) => editor.addMap('A', width, 1, 16, 1),
    (width: number) => WasmEditor.checkMapSize(width, 1, 16, 1),
  ]) {
    refused(() => ask(0), 'InvalidDimensions', /from 1 to 1024 tiles/);
    refused(() => ask(1.5), 'InvalidNumber', /integer/);
    refused(() => ask(257), 'ResourceLimit', /4112 × 1 pixels.* at most 256 × 1024 tiles/);
  }
  refused(() => editor.addMap(' ', 1, 1, 1, 1), 'InvalidLayerName', /map name/);
  refused(() => editor.renameItem(map, ''), 'InvalidLayerName', /map name/);
  refused(() => editor.mapRgba(map, 0, 0, 4, 1), 'OutsideImage', /./);
  for (const ask of [() => editor.mapSize(absent), () => editor.mapSize(HERO), () => editor.mapRgba(HERO, 0, 0, 1, 1)])
    refused(ask, 'InvalidReference', /./);
  expect(editor.revision()).toBe(0n);
});

it('REQ-019 refuses to delete the only image with its use on a map, not with being the last', () => {
  const editor = town();
  editor.deleteItem(HERO);
  editor.setTileSize(TREE, 2, 1);
  editor.addMap('Village', 1, 1, 2, 1);
  editor.beginOnMap(editor.maps()[0], 0, 'pencil', [0, 0], TREE, [0, 0, 1, 1]);
  editor.commit();
  for (const ask of [() => editor.checkDeletion(TREE), () => editor.deleteItem(TREE)])
    refused(ask, 'InvalidReference', /is used on map Village: .* layer /);
});

function alphasOf(pixels: Uint8Array) {
  return [...pixels].filter((_, index) => index % 4 === 3);
}

it('REQ-020 draws the cells asked for of a map', () => {
  const editor = releasing(WasmEditor.openJson(new TextEncoder().encode(TOWN_WITH_MAP)));
  const [map] = editor.maps();
  expect(alphasOf(editor.mapRgba(map, 0, 0, 3, 2))).toEqual([0, 0, 0, 0, 0, 255]);
  expect(alphasOf(editor.mapRgba(map, 2, 1, 1, 1))).toEqual([255]);
});

function village() {
  const editor = releasing(WasmEditor.openJson(new TextEncoder().encode(TOWN_WITH_MAP)));
  const [map] = editor.maps();
  const rows = () => JSON.parse(new TextDecoder().decode(editor.json())).maps[0].cells[0].rows;
  return { editor, map, rows };
}

it('REQ-020 places an area of tiles of an image on a map, redraws only that, and undoes it at once', () => {
  const { editor, map, rows } = village();
  editor.beginOnMap(map, 0, 'pencil', [1, 0], TREE, [1, 0, 2, 2]);
  expect([...editor.takeDirty(map)]).toEqual([1, 0, 2, 2]);
  expect(alphasOf(editor.mapRgba(map, 1, 0, 2, 2))).toEqual([255, 0, 0, 0]);
  editor.commit();
  expect(rows()).toEqual([
    [8, 2, 3],
    [0, 5, 6],
  ]);
  expect([...editor.takeDirty(TREE)]).toEqual([]);
  expect([editor.undo(), editor.canUndo(), editor.canRedo()]).toEqual([undefined, false, true]);
  expect(rows()).toEqual([
    [8, 1, 0],
    [0, 6, 7],
  ]);
  editor.redo();
  editor.leave();
  expect([editor.canUndo(), editor.canRedo()]).toEqual([false, false]);
});

it('REQ-004 and REQ-020 move, cut, copy, paste and clear cells of a map, only in that map', () => {
  const { editor, map, rows } = village();
  editor.addMap('Forest', 3, 2, 1, 1);
  const other = editor.maps()[1];
  expect([itemSnapshot(editor, map).copySize, editor.isFloating()]).toEqual([undefined, false]);
  editor.selection(map, undefined, 0, 'float', [0, 0, 3, 1]);
  editor.moveTo(1, 1);
  expect([[...editor.bounds()], editor.isFloating(), editor.revision()]).toEqual([[1, 1, 3, 1], true, 1n]);
  expect(() => editor.transform('flipX')).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
  editor.commit();
  expect([rows(), editor.isFloating()]).toEqual([
    [
      [0, 0, 0],
      [0, 8, 1],
    ],
    false,
  ]);
  editor.selection(map, undefined, 0, 'cut', [1, 1, 1, 1]);
  editor.selection(map, undefined, 0, 'clear', [2, 1, 1, 1]);
  expect(rows()).toEqual([
    [0, 0, 0],
    [0, 0, 0],
  ]);
  expect(itemSnapshot(editor, map).copySize).toEqual({ width: 1, height: 1 });
  for (const item of [other, HERO]) {
    expect(itemSnapshot(editor, item).copySize).toBeUndefined();
    expect(() => editor.paste(item, 0, 0, 0, 0)).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
  }
  editor.layer(map, 0, 'add');
  editor.paste(map, undefined, 1, 2, 0);
  editor.commit();
  const { maps } = JSON.parse(new TextDecoder().decode(editor.json()));
  expect(maps[0].cells[1].rows).toEqual([
    [0, 0, 8],
    [0, 0, 0],
  ]);
  editor.leave();
  expect(itemSnapshot(editor, map).copySize).toBeUndefined();
});

it('REQ-004 refuses to select in an image without a frame', () => {
  const { editor } = village();
  refused(() => editor.selection(HERO, undefined, 0, 'copy', [0, 0, 1, 1]), 'InvalidReference', /./);
});

it('REQ-019 and REQ-020 forget copied cells when a tile lost its number in another tab, and keep them otherwise', () => {
  for (const [change, isKept] of [
    [(other: WasmEditor) => other.renameItem(TREE, 'Oak'), true],
    [(other: WasmEditor) => other.deleteItem(HERO), false],
    [(other: WasmEditor) => other.setTileSize(HERO, 2, 1), false],
  ] as const) {
    const { editor, map } = village();
    editor.selection(map, undefined, 0, 'cut', [0, 0, 1, 1]);
    editor.selection(map, undefined, 0, 'clear', [0, 0, 3, 2]);
    const other = releasing(WasmEditor.openJson(editor.json()));
    change(other);
    editor.takeSaved(other.json(), [map]);
    expect(itemSnapshot(editor, map).copySize).toEqual(isKept ? { width: 1, height: 1 } : undefined);
  }
});

it('REQ-033 ends everything on a map although what floats is too large to be placed, and tells why', () => {
  const editor = releasing(WasmEditor.openJson(new TextEncoder().encode(townWithMapAsLargeAsCanBeSaved())));
  const before = editor.json();
  expect(before.length).toBe(16 * 1024 * 1024);
  editor.layer(VILLAGE, 0, 'lock');
  editor.undo();
  editor.selection(VILLAGE, undefined, 0, 'copy', [0, 0, 1, 1]);
  editor.paste(VILLAGE, undefined, 0, 2, 0);
  refused(() => editor.leave(), 'ResourceLimit', /these tiles .* 16 MiB/);
  expect([editor.isFloating(), editor.canUndo(), editor.canRedo()]).toEqual([false, false, false]);
  expect(itemSnapshot(editor, VILLAGE).copySize).toBeUndefined();
  expect(Buffer.compare(editor.json(), before)).toBe(0);
});

it('REQ-021 names the files of a map, the images its tiles come from, and gives the contents, in one order', () => {
  const { editor, map } = village();
  const names = ['map.png', 'map-tiles-1.png', 'map-tiles-2.png', 'map.tmj'];
  expect(editor.mapFileNames(map, 'map')).toEqual([names, [TREE, HERO]]);
  const files = editor.mapFiles(map, 'map');
  expect(files.map(([name]) => name)).toEqual(names);
  const [whole, tree, hero, tiled] = files.map(([, contents]) => contents);
  expect([sizeInHeader(whole), tree, hero]).toEqual([[3, 2], editor.png(TREE, 0), editor.png(HERO, 0)]);
  expect(JSON.parse(new TextDecoder().decode(tiled))).toMatchObject({
    layers: [{ name: 'Ground', data: [8, 1, 0, 0, 6, 7] }],
    tilesets: [
      { firstgid: 1, image: 'map-tiles-1.png' },
      { firstgid: 7, image: 'map-tiles-2.png' },
    ],
  });
  for (const ask of [() => editor.mapFileNames(TREE, 'map'), () => editor.mapFiles(TREE, 'map')])
    expect(ask).toThrow(expect.objectContaining({ name: 'InvalidReference' }));
});

it('REQ-020 tells the image and the place of the tile seen on a cell, or that there is none', () => {
  const { editor, map } = village();
  expect([...editor.pickTile(map, 1, 1)]).toEqual([1, 2, 1]);
  expect([...editor.pickTile(map, 0, 0)]).toEqual([0, 1, 0]);
  expect([...editor.pickTile(map, 2, 0)]).toEqual([]);
});

it('REQ-020 edits the layers of a map as those of an image', () => {
  const { editor, map } = village();
  editor.layer(map, 0, 'add');
  editor.rename(map, 1, 'Roofs');
  editor.layer(map, 1, 'down');
  editor.layer(map, 1, 'visibility');
  const { layers, canUndo } = itemSnapshot(editor, map);
  expect(layers.map(({ name, visible }) => [name, visible])).toEqual([
    ['Roofs', true],
    ['Ground', false],
  ]);
  expect(canUndo).toBe(true);
  expect(alphasOf(editor.mapRgba(map, 0, 0, 3, 2))).toEqual([0, 0, 0, 0, 0, 0]);
});

it('REQ-020 refuses tiles and cells that are not there with the reason of the core', () => {
  const { editor, map, rows } = village();
  const before = rows();
  const place = (at: number[], area: number[], image = TREE) => editor.beginOnMap(map, 0, 'pencil', at, image, area);
  refused(() => place([3, 0], [0, 0, 1, 1]), 'OutsideImage', /./);
  refused(() => place([0, 0], [2, 0, 2, 1]), 'OutsideImage', /./);
  refused(() => place([0, 0], [0.5, 0, 1, 1]), 'InvalidNumber', /integer/);
  refused(() => editor.beginOnMap(TREE, 0, 'pencil', [0, 0], TREE, [0, 0, 1, 1]), 'InvalidReference', /./);
  expect([rows(), editor.revision()]).toEqual([before, 0n]);
});

it('REQ-022 checks one frame against a console as the reading tool does, with the area of every tile', () => {
  const colors = Array.from({ length: 5 }, (_, index) => [index, 0, 0, 255]);
  const editor = releasing(projectWithImage('Test', 86, 81, new Uint8Array([[0, 0, 0, 0], ...colors].flat())));
  const [image] = editor.images();
  for (let x = 0; x < 86; x++) {
    editor.begin(image, 0, 0, 'pencil', [x, 0], (x % 5) + 1);
    editor.drag(0, 80);
    editor.commit();
  }
  const before = editor.revision();
  const check = editor.checkConsole(image, 0, 'nes');
  const [, text] = editor.read('check_console', JSON.stringify({ console: 'nes' }));
  const answer = JSON.parse(text);
  expect([answer.tile_limit, answer.wrong_colors]).toEqual([check.tile_limit, check.wrong_colors]);
  expect(check.crowded_tiles.map(({ x, y, colors: count }) => [x, y, count]).slice(0, 100)).toEqual(
    answer.crowded_tiles[0].tiles,
  );
  expect([check.crowded_tiles.length, answer.more_tiles]).toEqual([121, 21]);
  expect(check.crowded_tiles.at(-1)).toEqual({ x: 80, y: 80, width: 6, height: 1, colors: 5 });
  expect(editor.checkConsole(image, 0, 'game_boy').image_colors).toEqual({ used: 5, limit: 4 });
  expect([editor.revision(), editor.checkConsole(image, 0, 'snes')]).toEqual([
    before,
    { tile_limit: 16, wrong_colors: [], more_colors: 0, crowded_tiles: [] },
  ]);
  refused(() => editor.checkConsole(image, 0, 'mega_drive'), 'InvalidInput', /game_boy/);
  for (const frame of [1, 0xffffffff]) refused(() => editor.checkConsole(image, frame, 'nes'), 'InvalidReference', /./);
});

it('REQ-022 gives the page the first 100 missing colors and the number of the rest', () => {
  const colors = Array.from({ length: 102 }, (_, index) => [index, 1, 2, 255]);
  const editor = releasing(projectWithImage('Test', 102, 1, new Uint8Array([[0, 0, 0, 0], ...colors].flat())));
  const [image] = editor.images();
  for (let x = 0; x < 102; x++) {
    editor.begin(image, 0, 0, 'pencil', [x, 0], x + 1);
    editor.commit();
  }
  const { wrong_colors: listed, more_colors: more } = editor.checkConsole(image, 0, 'nes');
  expect([listed.length, listed[0].color, listed[99].color, more]).toEqual([100, '#000102FF', '#630102FF', 2]);
});
