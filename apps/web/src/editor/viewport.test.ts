// @vitest-environment jsdom
import { expect, it } from 'vitest';

import { fittedSize, initialView, imageCoordinate, moveView, pasteOrigin, resizeView, zoomAt } from './viewport';

it('REQ-009 preserves the last pixel of a 1024 square at both zoom limits', () => {
  const frame = new DOMRect(0.25, 24.5, 640, 480);
  const box = new DOMRect(-32147.75, -32283.5, 32768, 32768);
  const x = box.right - 16;
  const y = box.bottom - 16;
  const next = zoomAt(frame, box, { width: 1024, height: 1024 }, 32, 1, x, y);
  expect(next?.zoom).toBe(48);
  if (!next) throw new Error('missing zoom');
  const extent = 1024 * next.zoom;
  expect(imageCoordinate(x, frame.left + (frame.width - extent) / 2 + next.x, extent, 1024)).toBe(1023.5);
  expect(imageCoordinate(y, frame.top + (frame.height - extent) / 2 + next.y, extent, 1024)).toBe(1023.5);
  expect(zoomAt(frame, box, { width: 1024, height: 1024 }, 64, 1)).toBeUndefined();
  expect(zoomAt(frame, box, { width: 1024, height: 1024 }, 1, -1)).toBeUndefined();
  expect(moveView(frame, { width: 1024, height: 1024 }, 64, 1e8, -1e8)).toEqual({ zoom: 64, x: 33072, y: -32992 });
});

it('REQ-009 pans, zooms and centers a paste along the axes of a single-row image', () => {
  const frame = new DOMRect(0, 0, 640, 480);
  const size = { width: 1024, height: 1 };
  const box = new DOMRect(-7872, 232, 16384, 16);
  expect(moveView(frame, size, 16, 1e8, -1e8)).toEqual({ zoom: 16, x: 8496, y: -240 });
  expect(zoomAt(frame, box, size, 16, 1, 320, 240)).toEqual({ zoom: 24, x: 0, y: 0 });
  expect(pasteOrigin(frame, box, size, { width: 2, height: 1 }, 0, 0)).toEqual([511, 0]);
});

it.each([
  [1024, 1, 784, 649, 1],
  [1, 1024, 784, 649, 1],
  [256, 240, 784, 649, 2],
  [100, 10, 800, 600, 8],
  [100, 10, 799, 600, 6],
  [10, 100, 800, 600, 6],
  [10, 100, 800, 599, 4],
  [1024, 1024, 320, 240, 1],
  [32, 32, 784, 649, 16],
  [1, 1, 784, 649, 16],
  [256, 240, 0, 0, 16],
])('REQ-009 centers %i × %i within %i × %i at %i× on open', (width, height, w, h, zoom) => {
  expect(initialView({ width: w, height: h }, { width, height })).toEqual({ zoom, x: 0, y: 0 });
});

function frameOfHeight(height: number) {
  return new DOMRect(0, 0, 784, height);
}

it.each([
  ['as opened', 576, 16, 0, 435, 12, 0],
  ['as opened', 435, 12, 0, 576, 16, 0],
  ['smaller by choice', 576, 4, 0, 435, 4, 0],
  ['smaller by choice', 435, 4, 0, 576, 4, 0],
  ['smaller by choice and panned', 576, 4, 90, 435, 4, 90],
  ['smaller by choice and panned', 576, 4, 200, 160, 4, 0],
  ['smaller by choice', 576, 8, 0, 200, 6, 0],
  ['partly', 576, 24, 0, 1000, 24, 0],
  ['partly', 576, 16, 40, 1000, 16, 40],
])('REQ-009 shows a picture seen %s in %i px at %i× and %i px down in %i px at %i× and %i px', (...row) => {
  const [, before, zoom, y, after, nextZoom, nextY] = row;
  const size = { width: 32, height: 32 };
  expect(resizeView(frameOfHeight(before), frameOfHeight(after), size, { zoom, x: 0, y })).toEqual({
    zoom: nextZoom,
    x: 0,
    y: nextY,
  });
});

it('REQ-009 lowers a tiny picture enlarged by choice only as far as it has to', () => {
  const size = { width: 8, height: 8 };
  expect(resizeView(frameOfHeight(576), frameOfHeight(520), size, { zoom: 64, x: 0, y: 0 }).zoom).toBe(64);
  expect(resizeView(frameOfHeight(576), frameOfHeight(435), size, { zoom: 64, x: 0, y: 0 }).zoom).toBe(48);
});

it('REQ-033 enlarges a small picture by a whole number and shrinks a large one to its box', () => {
  const box = { width: 168, height: 128 };
  expect(fittedSize({ width: 32, height: 32 }, box)).toEqual({ width: 128, height: 128 });
  expect(fittedSize({ width: 50, height: 10 }, box)).toEqual({ width: 150, height: 30 });
  expect(fittedSize({ width: 100, height: 100 }, box)).toEqual({ width: 100, height: 100 });
  expect(fittedSize({ width: 256, height: 512 }, box)).toEqual({ width: 64, height: 128 });
});

it('REQ-033 keeps a very long picture at least one pixel thick', () => {
  const box = { width: 168, height: 128 };
  expect(fittedSize({ width: 1024, height: 1 }, box)).toEqual({ width: 168, height: 1 });
  expect(fittedSize({ width: 1, height: 1024 }, box)).toEqual({ width: 1, height: 128 });
});
