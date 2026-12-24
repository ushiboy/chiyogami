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
