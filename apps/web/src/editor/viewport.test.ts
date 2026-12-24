// @vitest-environment jsdom
import { expect, it } from 'vitest';

import { imageCoordinate, moveView, zoomAt } from './viewport';

it('REQ-009 preserves the last pixel of a 1024 square at both zoom limits', () => {
  const frame = new DOMRect(0.25, 24.5, 640, 480);
  const box = new DOMRect(-32147.75, -32283.5, 32768, 32768);
  const x = box.right - 16;
  const y = box.bottom - 16;
  const next = zoomAt(frame, box, 1024, 32, 1, x, y);
  expect(next?.zoom).toBe(48);
  if (!next) throw new Error('missing zoom');
  const extent = 1024 * next.zoom;
  expect(imageCoordinate(x, frame.left + (frame.width - extent) / 2 + next.x, extent, 1024)).toBe(1023.5);
  expect(imageCoordinate(y, frame.top + (frame.height - extent) / 2 + next.y, extent, 1024)).toBe(1023.5);
  expect(zoomAt(frame, box, 1024, 64, 1)).toBeUndefined();
  expect(zoomAt(frame, box, 1024, 1, -1)).toBeUndefined();
  expect(moveView(frame, 1024, 64, 1e8, -1e8)).toEqual({ zoom: 64, x: 33072, y: -32992 });
});
