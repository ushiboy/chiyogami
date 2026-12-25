const LEVELS = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];
export const INITIAL_VIEW = { zoom: 16, x: 0, y: 0 };

export function imageCoordinate(client: number, start: number, extent: number, size: number) {
  return ((client - start) * size) / extent;
}

type Size = { width: number; height: number };
export function initialView(frame: Size, size: Size) {
  if (!frame.width || !frame.height) return INITIAL_VIEW;
  const zoom =
    LEVELS.findLast(
      (level) => level <= INITIAL_VIEW.zoom && size.width * level <= frame.width && size.height * level <= frame.height,
    ) ?? LEVELS[0];
  return { ...INITIAL_VIEW, zoom };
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
  const zoom = step === 0 ? LEVELS[0] : LEVELS[LEVELS.indexOf(current) + step];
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

function limit(length: number, value: number, extent: number) {
  const max = (length + extent) / 2 - Math.min(16, length / 2, extent / 2);
  return Math.max(-max, Math.min(max, value));
}
function center(start: number, end: number, length: number, size: number) {
  return Math.max(0, Math.min(size - length, Math.floor((start + end - length) / 2)));
}
