import { WasmEditor } from './core';

export function projectWithImage(name: string, width: number, height: number, palette: Uint8Array) {
  const editor = new WasmEditor(name);
  try {
    editor.addImage('Image 1', width, height, palette);
    return WasmEditor.openJson(editor.json());
  } finally {
    editor.free();
  }
}

export function revisionOf(editor: WasmEditor): string {
  return JSON.parse(editor.read('get_project', '{}')[1]).revision;
}

export const TOWN = [
  {
    id: '00000000-0000-4000-8000-000000000001',
    name: 'Hero',
    width: 2,
    height: 1,
    palette: ['#00000000', '#112233FF'],
    layers: [{ id: '00000000-0000-4000-8000-000000000011', name: 'Body', visible: true, locked: false }],
    frames: [
      {
        id: '00000000-0000-4000-8000-000000000111',
        duration_ms: 100,
        cels: [{ layer_id: '00000000-0000-4000-8000-000000000011', pixels: '0100' }],
      },
    ],
    ranges: [
      { name: 'same', from: '00000000-0000-4000-8000-000000000111', to: '00000000-0000-4000-8000-000000000111' },
    ],
    tiles: null,
  },
  {
    id: '00000000-0000-4000-8000-000000000002',
    name: 'Tree',
    width: 3,
    height: 2,
    palette: ['#00000000', '#445566FF', '#778899FF'],
    layers: [
      { id: '00000000-0000-4000-8000-000000000021', name: 'Trunk', visible: true, locked: false },
      { id: '00000000-0000-4000-8000-000000000022', name: 'Leaves', visible: true, locked: false },
    ],
    frames: ['00000000-0000-4000-8000-000000000211', '00000000-0000-4000-8000-000000000212'].map((id, index) => ({
      id,
      duration_ms: 50 + index * 20,
      cels: [
        { layer_id: '00000000-0000-4000-8000-000000000021', pixels: index ? '000000000002' : '000200000000' },
        { layer_id: '00000000-0000-4000-8000-000000000022', pixels: '000000000000' },
      ],
    })),
    ranges: [
      { name: 'same', from: '00000000-0000-4000-8000-000000000212', to: '00000000-0000-4000-8000-000000000212' },
    ],
    tiles: null,
  },
];

export const [HERO, TREE] = TOWN.map(({ id }) => id);
export const VILLAGE = '00000000-0000-4000-8000-000000000003';
export const [TREE_FRAME, TREE_LAST_FRAME] = TOWN[1].frames.map(({ id }) => id);

const PROJECT = {
  schema_version: 5,
  id: '00000000-0000-4000-8000-000000000000',
  name: 'Town',
  images: TOWN,
  maps: [],
};
export const TOWN_PROJECT = JSON.stringify(PROJECT);

export const TOWN_WITH_MAP = JSON.stringify({
  ...PROJECT,
  images: [
    { ...TOWN[0], tiles: { first: 7, width: 1, height: 1 } },
    { ...TOWN[1], tiles: { first: 1, width: 1, height: 1 } },
  ],
  maps: [
    {
      id: VILLAGE,
      name: 'Village',
      width: 3,
      height: 2,
      tile_width: 1,
      tile_height: 1,
      layers: [{ id: '00000000-0000-4000-8000-000000000031', name: 'Ground', visible: true, locked: false }],
      cells: [
        {
          layer_id: '00000000-0000-4000-8000-000000000031',
          rows: [
            [8, 1, 0],
            [0, 6, 7],
          ],
        },
      ],
    },
  ],
});
