const LEVELS = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];
export const INITIAL_VIEW = { zoom: 16, x: 0, y: 0 };
export const ARROWS = new Map([
  ['ArrowRight', [1, 0]],
  ['ArrowLeft', [-1, 0]],
  ['ArrowDown', [0, 1]],
  ['ArrowUp', [0, -1]],
]);

export function imageCoordinate(client: number, start: number, extent: number, size: number) {
  return ((client - start) * size) / extent;
}

export type Point = { x: number; y: number };
export type Size = { width: number; height: number };
type View = typeof INITIAL_VIEW;
export function clampTo({ width, height }: Size, x: number, y: number): Point {
  return { x: Math.max(0, Math.min(width - 1, x)), y: Math.max(0, Math.min(height - 1, y)) };
}

export function areaBetween(from: Point, to: Point) {
  return {
    x: Math.min(from.x, to.x),
    y: Math.min(from.y, to.y),
    width: Math.abs(from.x - to.x) + 1,
    height: Math.abs(from.y - to.y) + 1,
  };
}

export function fittedSize({ width, height }: Size, box: Size) {
  const ratio = Math.min(box.width / width, box.height / height);
  const scale = ratio > 1 ? Math.floor(ratio) : ratio;
  return { width: Math.max(1, width * scale), height: Math.max(1, height * scale) };
}

export function initialView(frame: Size, size: Size) {
  return fit(frame, size, INITIAL_VIEW.zoom);
}

export function resizeView(before: Size, after: DOMRect, size: Size, view: View) {
  if (!isWhole(before, size, view)) return moveView(after, size, view.zoom, view.x, view.y);
  if (view.zoom === initialView(before, size).zoom) return initialView(after, size);
  return isWhole(after, size, view) ? view : fit(after, size, view.zoom);
}

export function moveView(frame: DOMRect, size: Size, zoom: number, x: number, y: number) {
  return { zoom, x: limit(frame.width, x, size.width * zoom), y: limit(frame.height, y, size.height * zoom) };
}

export function zoomAt(
  frame: DOMRect,
  box: DOMRect,
  size: Size,
  current: number,
  step: number,
  x = frame.left + frame.width / 2,
  y = frame.top + frame.height / 2,
) {
  const zoom = step === 0 ? LEVELS[0] : levelAfter(current, step);
  if (!zoom) return;
  const left = x - frame.left - frame.width / 2;
  const top = y - frame.top - frame.height / 2;
  return moveView(
    frame,
    size,
    zoom,
    left + (size.width / 2 - imageCoordinate(x, box.left, box.width, size.width)) * zoom,
    top + (size.height / 2 - imageCoordinate(y, box.top, box.height, size.height)) * zoom,
  );
}

export function levelAfter(zoom: number, step: number): number | undefined {
  return LEVELS[LEVELS.indexOf(zoom) + step];
}

export function pasteOrigin(
  frame: DOMRect,
  box: DOMRect,
  size: Size,
  block: Size,
  x: number,
  y: number,
): [number, number] {
  const left = Math.max(0, imageCoordinate(frame.left, box.left, box.width, size.width));
  const right = Math.min(size.width, imageCoordinate(frame.right, box.left, box.width, size.width));
  const top = Math.max(0, imageCoordinate(frame.top, box.top, box.height, size.height));
  const bottom = Math.min(size.height, imageCoordinate(frame.bottom, box.top, box.height, size.height));
  if (left >= right || top >= bottom || (x < right && x + block.width > left && y < bottom && y + block.height > top))
    return [x, y];
  return [center(left, right, block.width, size.width), center(top, bottom, block.height, size.height)];
}

function fit(frame: Size, size: Size, largest: number) {
  const centered = { zoom: largest, x: 0, y: 0 };
  if (!frame.width || !frame.height) return centered;
  const zoom = LEVELS.findLast((level) => level <= largest && isWhole(frame, size, { ...centered, zoom: level }));
  return { ...centered, zoom: zoom ?? LEVELS[0] };
}
function isWhole(frame: Size, size: Size, { zoom, x, y }: View) {
  return size.width * zoom + 2 * Math.abs(x) <= frame.width && size.height * zoom + 2 * Math.abs(y) <= frame.height;
}
function limit(length: number, value: number, extent: number) {
  const max = (length + extent) / 2 - Math.min(16, length / 2, extent / 2);
  return Math.max(-max, Math.min(max, value));
}
function center(start: number, end: number, length: number, size: number) {
  return Math.max(0, Math.min(size - length, Math.floor((start + end - length) / 2)));
}
