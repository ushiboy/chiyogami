import { expect, it } from 'vitest';

import { bandRows } from './bands';

it.each<[string, [number, number][], number[]]>([
  ['no ranges', [], []],
  [
    'neighbours share a row',
    [
      [0, 3],
      [4, 7],
      [8, 8],
    ],
    [1, 1, 1],
  ],
  [
    'a shared end needs another row',
    [
      [0, 3],
      [3, 5],
    ],
    [1, 2],
  ],
  [
    'the outer of nested ranges is on top whatever their order',
    [
      [1, 2],
      [0, 5],
      [1, 4],
    ],
    [3, 1, 2],
  ],
  [
    'equal ranges stack',
    [
      [2, 2],
      [2, 2],
      [2, 2],
    ],
    [1, 2, 3],
  ],
  [
    'a row is used again once its range has ended',
    [
      [0, 5],
      [1, 2],
      [3, 4],
      [6, 6],
    ],
    [1, 2, 2, 1],
  ],
])('REQ-017 stacks the bands of ranges: %s', (_case, spans, rows) => {
  expect(bandRows(spans.map(([first, last]) => ({ first, last })))).toEqual(rows);
});
