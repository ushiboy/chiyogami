// @vitest-environment jsdom
import { expect, it } from 'vitest';

import {
  fittedSize,
  grabScrollbar,
  initialView,
  imageCoordinate,
  moveView,
  pasteOrigin,
  resizeView,
  scrollbarOf,
  scrollView,
  zoomAt,
} from './viewport';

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
  ['near the right edge', 26.5, -8, -84],
  ['near the left edge', 5.5, 8, 84],
  ['near the center', 16.5, -4, -4],
])('REQ-009 zooms at a point %s without hiding any of an axis that fits', (_name, at, x, y) => {
  const frame = new DOMRect(0, 0, 784, 649);
  const box = new DOMRect(136, 68.5, 512, 512);
  const point = at * 16;
  expect(zoomAt(frame, box, { width: 32, height: 32 }, 16, 1, box.x + point, box.y + point)).toEqual({
    zoom: 24,
    x,
    y,
  });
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

it.each([
  ['seen whole', 512, 0, 0, 0, 640, 0],
  ['seen whole and panned to the edge', 512, 64, 0, 0, 640, 0],
  ['larger than the viewport', 1280, 0, 320, 640, 320, 160],
  ['at its start', 1280, 320, 0, 640, 320, 0],
  ['at its end', 1280, -320, 640, 640, 320, 320],
  ['panned past its start', 1280, 640, 0, 960, 256, 0],
  ['small and partly hidden at its start', 512, -192, 128, 128, 1600 / 3, 320 / 3],
  ['small and partly hidden at its end', 512, 192, 0, 128, 1600 / 3, 0],
  ['much larger than the viewport', 65536, 0, 32448, 64896, 24, 308],
])('REQ-009 shows a picture %s, %i px long and %i px along, by the scrollbar', (...row) => {
  const [, extent, offset, value, max, thumb, start] = row;
  const bar = scrollbarOf(640, extent, offset);
  expect([bar.value, bar.max]).toEqual([value, max]);
  expect(bar.thumb).toBeCloseTo(thumb);
  expect(bar.start).toBeCloseTo(start);
});

it('REQ-009 pans with the thumb held where it was pressed and stops at the edges of the picture', () => {
  const offsetAt = grabScrollbar(640, 1280, 0, 200);
  expect([200, 210, 0, 9999].map((to) => offsetAt?.(to))).toEqual([0, -20, 320, -320]);
});

it('REQ-009 stops exactly at the edges of a picture that hides half a pixel on each side', () => {
  const offsetAt = grabScrollbar(641, 1280, 0, 320);
  expect([0, 9999].map((to) => offsetAt?.(to))).toEqual([319.5, -319.5]);
  expect(scrollbarOf(640.25, 640, -0.375).max).toBe(0);
});

it('REQ-009 brings the center of the thumb to a press beside it and goes on from there', () => {
  const offsetAt = grabScrollbar(640, 1280, 0, 500);
  expect([500, 490, 0].map((to) => offsetAt?.(to))).toEqual([-320, -320, 320]);
  expect(grabScrollbar(640, 1280, 320, 420)?.(420)).toBe(-200);
});

it('REQ-009 leaves a picture panned into the margin in place until its thumb moves', () => {
  const offsetAt = grabScrollbar(640, 1280, 640, 10);
  expect([10, 9999].map((to) => offsetAt?.(to))).toEqual([640, -320]);
});

it.each([
  [640, 300, 40],
  [640, 400, -160],
  [-640, 340, -40],
])('REQ-009 brings a picture %i px into the margin to a press at %i px of the track', (offset, at, expected) => {
  const next = grabScrollbar(640, 1280, offset, at)?.(at) ?? NaN;
  const { start, thumb } = scrollbarOf(640, 1280, next);
  expect(next).toBe(expected);
  expect(start + thumb / 2).toBe(at);
});

it.each([
  [1280, 640, 100, [110, 164, 200]],
  [1280, -640, 500, [490, 436, 400]],
  [512, 192, 500, [510, 530, 600]],
  [512, -192, 200, [190, 150, 100]],
  [32768, 16400, 12, [13, 112, 512]],
  [32768, -16400, 628, [627, 528, 128]],
])(
  'REQ-009 keeps the inner end of the thumb of a picture %i px long and %i px along at the pointer',
  (extent, offset, at, moves) => {
    const innerEnd = (along: number) => {
      const { start, thumb } = scrollbarOf(640, extent, along);
      return offset > 0 ? start + thumb : start;
    };
    const offsetAt = grabScrollbar(640, extent, offset, at);
    expect(offsetAt?.(at)).toBe(offset);
    for (const to of moves) expect(innerEnd(offsetAt?.(to) ?? NaN) - innerEnd(offset)).toBeCloseTo(to - at);
  },
);

it.each([
  [192, 100, [210, 9999], 64],
  [-192, 540, [430, -9999], -64],
])('REQ-009 stops a small picture %i px into the margin where it is seen whole', (offset, at, moves, expected) => {
  const offsetAt = grabScrollbar(640, 512, offset, at);
  expect(moves.map((to) => offsetAt?.(to))).toEqual([expected, expected]);
});

it.each([
  ['the picture is seen whole', 640, 512, 0],
  ['the thumb fills the track', 20, 512, -200],
])('REQ-009 takes no hold of the scrollbar while %s', (_name, length, extent, offset) => {
  expect(grabScrollbar(length, extent, offset, length / 2)).toBeUndefined();
});

it.each([
  ['a picture seen whole stays', 512, 0, 50, 0],
  ['a picture seen whole stays', 512, 0, -50, 0],
  ['a larger picture moves', 1280, 0, 50, -50],
  ['a larger picture stops at its end', 1280, -300, 50, -320],
  ['a larger picture stops at its start', 1280, 300, -50, 320],
  ['a picture past its start goes no further', 1280, 640, -50, 640],
  ['a picture past its end goes no further', 1280, -640, 50, -640],
  ['a picture past its start comes back', 1280, 640, 50, 590],
  ['a picture past its end comes back', 1280, -640, -50, -590],
  ['a picture past its start comes back as far as its end', 1280, 640, 9999, -320],
  ['a small picture in the margin goes no further', 512, 192, -50, 192],
  ['a small picture in the margin comes back', 512, 192, 50, 142],
  ['a small picture in the margin comes back as far as the center', 512, 192, 9999, 0],
])('REQ-009 by the wheel %s: %i px long and %i px along, turned by %i px', (...row) => {
  const [, extent, offset, by, expected] = row;
  const [frame, size] = [
    { width: 640, height: 640 },
    { width: extent / 16, height: extent / 16 },
  ];
  expect(scrollView(frame, size, { zoom: 16, x: offset, y: 0 }, by, 0)).toEqual({ zoom: 16, x: expected, y: 0 });
  expect(scrollView(frame, size, { zoom: 16, x: 0, y: offset }, 0, by)).toEqual({ zoom: 16, x: 0, y: expected });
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
