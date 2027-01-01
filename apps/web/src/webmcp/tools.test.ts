// @vitest-environment jsdom
// @vitest-environment-options {"url":"http://localhost/"}
import { installWebMCP } from '@w3c/webmcp-polyfill';
import { beforeAll, beforeEach, describe, expect, it, onTestFinished, vi } from 'vitest';

import { WasmEditor } from '../editor/core';
import { projectWithImage } from '../editor/townForTests';
import { editorTools, registerEditorTools } from './tools';

const NAMES = ['get_project', 'get_pixels', 'get_tiles', 'preview_image', 'check_console', 'get_console'];
const PNG_FROM_THE_SERVER =
  'iVBORw0KGgoAAAANSUhEUgAAAAgAAAAECAYAAACzzX7wAAAANklEQVR4nIXMOw0AMBACUNKcI0TVQi1UAqLQ1M/QpMMl9xYWICQtHCRvoI+JX0Mh3tJ2WigfNgNHB9hM0gMeAAAAAElFTkSuQmCC';
const EVERY_FRAME_FROM_THE_SERVER =
  'iVBORw0KGgoAAAANSUhEUgAAABAAAAAECAYAAACHtL/sAAAARElEQVR4nKWOywkAIAxDg3SjruAKrqAruIIjdKjO5Ocg1IKnvksIgSQkIhMbZj6C1gcstWTYXFUfnxCEfLPnt3x9+MEC7BEScDEy6X4AAAAASUVORK5CYII=';
const TILE_NUMBERS_FROM_THE_SERVER =
  'iVBORw0KGgoAAAANSUhEUgAAACAAAAAQCAYAAAB3AH1ZAAAAnUlEQVR4nM2VzRGFIAyEN288PEuwDjlytAX7oiiOUIcl6A11HDzgX4AZ5TsGlkl2klABcGAgpTyNa62RoyduAsaY07gQAhzarj/E6mlAFQad2/IhIsTgdR6u/oeP2R0IK4glrJjrZDkO+ExznYjtoXIceMJae3ueOj3lTsFb+6C8KUglVf+9A+svpZS6vPDU/at+/DdIhZYH8jZPJjPz2DRJ9astnwAAAABJRU5ErkJggg==';
const LONG_MAP_FROM_THE_SERVER =
  'iVBORw0KGgoAAAANSUhEUgAAAlgAAAABCAYAAAACeNDKAAAALElEQVR4nO3FIQEAMAhEUcQaXZbZSeQsKS8ThMB+9U7+6nw3bIckRERERFw6QV2ElTv2tDYAAAAASUVORK5CYII=';
const PALETTE = new Uint8Array([0, 0, 0, 0, 0x33, 0x44, 0x55, 0xff]);

const ABSENT_LAYER = '45ec890c-788e-4a34-bfa7-7bd9ac8cd36b';

let open: WasmEditor | null = null;

function modelContext(): WebMCP.ModelContext {
  const context = document.modelContext;
  if (!context) throw new Error('the polyfill installs document.modelContext');
  return context;
}

async function pageTools() {
  return (await modelContext().getTools()).filter(({ name }) => NAMES.includes(name));
}

function bottomLayer(): string {
  return JSON.parse(open?.layers(open.images()[0]) ?? '')[0].id;
}

async function call(name: string, input: object = {}) {
  const tool = (await pageTools()).find((candidate) => candidate.name === name);
  if (!tool) throw new Error(`${name} is registered`);
  return JSON.parse(await modelContext().executeTool(tool, input));
}

async function answer(name: string, input: object) {
  const { content, isError } = await call(name, input);
  return { isError, image: content.at(-2)?.data, ...JSON.parse(content.at(-1).text) };
}

async function consoleRefusal(input: object) {
  const { isError, error, message } = await answer('get_console', input);
  return { isError, error, message };
}

function install() {
  vi.stubGlobal('isSecureContext', true);
  installWebMCP();
}

describe('editorTools', () => {
  beforeAll(() => {
    install();
    return registerEditorTools(
      modelContext(),
      editorTools(() => open),
    );
  });

  beforeEach(() => {
    const editor = projectWithImage('Test', 2, 1, PALETTE);
    editor.begin(editor.images()[0], 0, 0, 'pencil', [1, 0], 1);
    editor.commit();
    open = editor;
    return () => editor.free();
  });

  it('REQ-013 describes the reading tools with closed schemas and no editing tool', async () => {
    const tools = editorTools(() => open);
    expect(tools.map(({ name }) => name)).toEqual(NAMES);
    for (const { description, inputSchema } of tools) {
      expect(description).not.toBe('');
      expect(inputSchema).toMatchObject({ type: 'object', additionalProperties: false });
    }
    expect(await modelContext().getTools()).toHaveLength(NAMES.length);
  });

  it('REQ-013 answers with the image first and the JSON text after it', async () => {
    const preview = await call('preview_image', { scale: 4 });
    expect(preview).toEqual({
      content: [
        { type: 'image', mimeType: 'image/png', data: PNG_FROM_THE_SERVER },
        { type: 'text', text: expect.any(String) },
      ],
      isError: false,
    });
    expect(JSON.parse(preview.content[1].text)).toEqual({
      revision: expect.stringMatching(/^[0-9a-f]{8}-1$/),
      x: 0,
      y: 0,
      width: 2,
      height: 1,
      scale: 4,
    });
    const pixels = await call('get_pixels', { layer: bottomLayer(), x: 0, y: 0, width: 2, height: 1 });
    expect(pixels.content).toHaveLength(1);
    expect(JSON.parse(pixels.content[0].text).rows).toEqual(['0001']);
  });

  it('REQ-016 shows every frame in one picture as the server does and lists where each is', async () => {
    open?.frame(open.frames(open.images()[0])[0], 'addFrame');
    const [first, second] = open?.frames(open.images()[0]) ?? [];
    open?.setDuration(second, second, 250);
    const preview = await call('preview_image', { frame: 'all', scale: 4 });
    expect(preview.content[0].data).toBe(EVERY_FRAME_FROM_THE_SERVER);
    expect(JSON.parse(preview.content[1].text)).toEqual({
      revision: expect.stringMatching(/-3$/),
      x: 0,
      y: 0,
      width: 2,
      height: 1,
      scale: 4,
      frames: [
        { id: first, position: 0, at: [0, 0], duration_ms: 100 },
        { id: second, position: 1, at: [8, 0], duration_ms: 250 },
      ],
    });
    expect(
      (await call('get_pixels', { layer: bottomLayer(), x: 0, y: 0, width: 1, height: 1, frame: 'all' })).isError,
    ).toBe(true);
  });

  it('REQ-016 shows the numbers of the tiles as the server does', async () => {
    open?.setTileSize(open.images()[0], 1, 1);
    expect(await answer('preview_image', { scale: 16, tile_numbers: true })).toEqual({
      isError: false,
      image: TILE_NUMBERS_FROM_THE_SERVER,
      revision: expect.any(String),
      x: 0,
      y: 0,
      width: 2,
      height: 1,
      scale: 16,
    });
  });

  it('REQ-016 answers about each image of a project as the server does', async () => {
    const file = JSON.parse(new TextDecoder().decode(open?.json()));
    const star = file.images[0];
    const [image, layer, frame] = [ABSENT_LAYER, crypto.randomUUID(), crypto.randomUUID()];
    const tree = {
      ...star,
      id: image,
      name: 'Tree',
      layers: [{ ...star.layers[0], id: layer }],
      frames: [{ ...star.frames[0], id: frame, cels: [{ layer_id: layer, pixels: '0001' }] }],
    };
    const blank = { ...star.frames[0], cels: [{ layer_id: star.layers[0].id, pixels: '00' }] };
    file.images = [{ ...star, width: 1, frames: [blank] }, tree];
    const editor = WasmEditor.openJson(new TextEncoder().encode(JSON.stringify(file)));
    onTestFinished(() => editor.free());
    open = editor;

    const { images } = await answer('get_project', {});
    expect(images.map(({ id, name, width }: Record<string, unknown>) => [id, name, width])).toEqual([
      [star.id, 'Image 1', 1],
      [image, 'Tree', 2],
    ]);
    for (const chosen of [{ image }, { frame }, { image, frame }]) {
      expect((await answer('preview_image', { ...chosen, scale: 4 })).image).toBe(PNG_FROM_THE_SERVER);
    }
    expect((await answer('get_pixels', { layer, x: 0, y: 0, width: 2, height: 1 })).rows).toEqual(['0001']);
    expect(await answer('preview_image', {})).toMatchObject({
      error: 'InvalidInput',
      message: 'the project has 2 images; pass image, an ID from get_project or validate',
    });
    expect(await answer('preview_image', { image: star.id, frame })).toMatchObject({
      error: 'InvalidReference',
      message: expect.stringContaining(`"${star.id}"`),
    });
  });

  it('REQ-016 reads and shows the maps of a project as the server does', async () => {
    const file = JSON.parse(new TextDecoder().decode(open?.json()));
    const [map, layer] = [crypto.randomUUID(), crypto.randomUUID()];
    file.images[0].tiles = { first: 5, width: 1, height: 1 };
    file.maps = [
      {
        id: map,
        name: 'Village',
        width: 2,
        height: 1,
        tile_width: 1,
        tile_height: 1,
        layers: [{ id: layer, name: 'Ground', visible: true, locked: false }],
        cells: [{ layer_id: layer, rows: [[0, 6]] }],
      },
    ];
    const editor = WasmEditor.openJson(new TextEncoder().encode(JSON.stringify(file)));
    onTestFinished(() => editor.free());
    open = editor;

    const { images, maps } = await answer('get_project', {});
    expect(images[0].tiles).toEqual({ first: 5, columns: 2, count: 2, tile_size: [1, 1] });
    expect(maps).toEqual([
      expect.objectContaining({ id: map, name: 'Village', width: 2, height: 1, tile_size: [1, 1] }),
    ]);
    expect((await answer('get_tiles', { layer, x: 0, y: 0, width: 2, height: 1 })).rows).toEqual([[0, 6]]);
    const preview = await answer('preview_image', { map, scale: 4 });
    expect(preview).toMatchObject({ isError: false, image: PNG_FROM_THE_SERVER, width: 2, height: 1, scale: 4 });
    expect((await answer('get_tiles', { layer, x: 2, y: 0, width: 1, height: 1 })).message).toMatch(/outside the map/);
  });

  it('REQ-016 shows a map too large for a preview whole, as the server does', async () => {
    const file = JSON.parse(new TextDecoder().decode(open?.json()));
    const [map, layer] = [crypto.randomUUID(), crypto.randomUUID()];
    file.images[0].tiles = { first: 1, width: 2, height: 1 };
    file.maps = [
      {
        id: map,
        name: 'Road',
        width: 600,
        height: 1,
        tile_width: 2,
        tile_height: 1,
        layers: [{ id: layer, name: 'Ground', visible: true, locked: false }],
        cells: [{ layer_id: layer, rows: [[1, ...Array(599).fill(0)]] }],
      },
    ];
    const editor = WasmEditor.openJson(new TextEncoder().encode(JSON.stringify(file)));
    onTestFinished(() => editor.free());
    open = editor;

    expect(await answer('preview_image', { map })).toMatchObject({
      isError: false,
      image: LONG_MAP_FROM_THE_SERVER,
      width: 600,
      height: 1,
      scale: 0.5,
    });
    expect(await answer('preview_image', { map, scale: 1 })).toMatchObject({
      error: 'ResourceLimit',
      message: expect.stringContaining('omit scale'),
    });
  });

  it('REQ-013 answers calls through WebMCP and through the bridge alike', async () => {
    const tools = editorTools(() => open);
    for (const [name, input] of [
      ['get_project', {}],
      ['get_pixels', { layer: bottomLayer(), x: 1, y: 0, width: 1, height: 1 }],
      ['get_pixels', { layer: ABSENT_LAYER, x: 1, y: 0, width: 1, height: 1 }],
      ['preview_image', { scale: 3 }],
      ['preview_image', { frame: 'all' }],
      ['preview_image', { tile_numbers: true }],
      ['check_console', { console: 'nes' }],
      ['get_console', { console: 'nes' }],
      ['get_console', { console: 'mega_drive' }],
    ] as const) {
      const bridged = tools
        .find((tool) => tool.name === name)
        ?.execute(input, { signal: new AbortController().signal });
      expect(await call(name, input)).toEqual(JSON.parse(JSON.stringify(bridged)));
    }
  });

  const pixels = { layer: ABSENT_LAYER, x: 0, y: 0, width: 1, height: 1 };
  it.each([
    ['get_project', { extra: 1 }, 'InvalidInput', /extra/],
    ['get_project', { op: 'get_pixels' }, 'InvalidInput', /op/],
    ['preview_image', { frame: 'ALL' }, 'InvalidInput', /"all".*get_project/],
    ['preview_image', { zoom: 2 }, 'InvalidInput', /zoom/],
    ['preview_image', { tile_numbers: true }, 'InvalidInput', /set_tile_size/],
    ['preview_image', { tile_numbers: 1 }, 'InvalidInput', /boolean/],
    ['preview_image', { scale: '2' }, 'InvalidInput', /string/],
    ['preview_image', { scale: [2] }, 'InvalidInput', /sequence/],
    ['preview_image', { scale: 0 }, 'InvalidInput', /nonzero/],
    ['preview_image', { scale: 10_000 }, 'ResourceLimit', /scale/],
    ['preview_image', { x: 2 }, 'OutsideImage', /./],
    ['get_pixels', pixels, 'InvalidReference', new RegExp(ABSENT_LAYER, 'u')],
    ['get_pixels', { ...pixels, layer: 'layer-1' }, 'InvalidInput', /UUID/],
    ['get_pixels', { layer: ABSENT_LAYER }, 'InvalidInput', /missing/],
  ])('REQ-013 gives the refusal of %s with %j as a value', async (name, input, error, message) => {
    const refusal = await call(name, input);
    expect(refusal).toEqual({ content: [{ type: 'text', text: expect.any(String) }], isError: true });
    expect(JSON.parse(refusal.content[0].text)).toEqual({
      error,
      message: expect.stringMatching(message),
      revision: expect.stringMatching(/-1$/),
    });
  });

  it.each([1.5, -1, 2 ** 32, 2 ** 32 + 1, 2 ** 64, NaN, Infinity, -Infinity, 1n])(
    'REQ-013 refuses %s as a number instead of wrapping, cutting or ignoring it',
    (bad) => {
      const tools = editorTools(() => open);
      const run = (name: string, input: Record<string, unknown>) =>
        tools.find((tool) => tool.name === name)?.execute(input, { signal: new AbortController().signal });
      const refused = {
        isError: true,
        content: [{ type: 'text', text: expect.stringContaining('"error":"InvalidInput"') }],
      };
      for (const field of ['x', 'y', 'width', 'height', 'scale']) {
        expect(run('preview_image', { [field]: bad })).toEqual(refused);
        if (field !== 'scale') expect(run('get_pixels', { ...pixels, [field]: bad })).toEqual(refused);
      }
    },
  );

  it('REQ-013 says that no project is open instead of throwing', async () => {
    open = null;
    for (const name of NAMES.filter((candidate) => candidate !== 'get_console')) {
      const refusal = await call(name);
      expect(refusal.isError).toBe(true);
      expect(JSON.parse(refusal.content[0].text)).toEqual({ error: 'NoProject', message: expect.any(String) });
    }
  });

  it('REQ-022 tells the limits and colors of each console whether or not a project is open', async () => {
    const consoles = ['game_boy', 'game_boy_color', 'nes', 'snes'];
    const read = async () => [
      ...(await Promise.all(consoles.map((name) => answer('get_console', { console: name })))),
      ...(await Promise.all([{}, { console: 'mega_drive' }, { console: 'nes', image: null }].map(consoleRefusal))),
    ];
    const refused = { isError: true, error: 'InvalidInput', message: expect.any(String) };
    const withProject = await read();
    open = null;
    const without = await read();

    expect(without).toEqual(withProject);
    const [gameBoy, gameBoyColor, nes, snes, ...refusals] = without;
    expect(gameBoy).toEqual({ isError: false, tile_limit: 4, image_limit: 4 });
    expect(gameBoyColor).toEqual({ isError: false, tile_limit: 4 });
    expect(nes).toEqual({ isError: false, tile_limit: 4, colors: expect.any(Array) });
    expect(nes.colors).toHaveLength(54);
    expect(nes.colors[0]).toBe('#575757FF');
    expect(snes).toEqual({ isError: false, tile_limit: 16 });
    expect(refusals).toEqual([refused, refused, refused]);
  });
});

it('REQ-013 removes the tools from the page when they are unregistered', async () => {
  install();
  onTestFinished(() => void vi.unstubAllGlobals());
  const unregister = registerEditorTools(
    modelContext(),
    editorTools(() => null),
  );
  await expect.poll(pageTools).toHaveLength(NAMES.length);

  unregister();

  await expect.poll(pageTools).toHaveLength(0);
});
