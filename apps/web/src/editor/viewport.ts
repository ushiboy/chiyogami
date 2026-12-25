const LEVELS = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];
export const INITIAL_VIEW = { zoom: 16, x: 0, y: 0 };

export function imageCoordinate(client: number, start: number, extent: number, size: number) {
  return ((client - start) * size) / extent;
}

export function moveView(frame: DOMRect, size: number, zoom: number, x: number, y: number) {
  const extent = size * zoom;
  function limit(length: number, value: number) {
    const max = (length + extent) / 2 - Math.min(16, length / 2, extent / 2);
    return Math.max(-max, Math.min(max, value));
  }
  return { zoom, x: limit(frame.width, x), y: limit(frame.height, y) };
}

export function zoomAt(
  frame: DOMRect,
  box: DOMRect,
  size: number,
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
    left + (size / 2 - imageCoordinate(x, box.left, box.width, size)) * zoom,
    top + (size / 2 - imageCoordinate(y, box.top, box.height, size)) * zoom,
  );
}

export function pasteOrigin(
  frame: DOMRect,
  box: DOMRect,
  size: number,
  block: { width: number; height: number },
  x: number,
  y: number,
): [number, number] {
  const left = Math.max(0, imageCoordinate(frame.left, box.left, box.width, size));
  const right = Math.min(size, imageCoordinate(frame.right, box.left, box.width, size));
  const top = Math.max(0, imageCoordinate(frame.top, box.top, box.height, size));
  const bottom = Math.min(size, imageCoordinate(frame.bottom, box.top, box.height, size));
  if (left >= right || top >= bottom || (x < right && x + block.width > left && y < bottom && y + block.height > top))
    return [x, y];
  function center(start: number, end: number, length: number) {
    return Math.max(0, Math.min(size - length, Math.floor((start + end - length) / 2)));
  }
  return [center(left, right, block.width), center(top, bottom, block.height)];
}
