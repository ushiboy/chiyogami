import { type PointerEvent, useState } from 'react';

import type { WasmEditor } from './editor/core';
import type { Point } from './editor/viewport';
import { messageOf } from './messageOf';
import type { useViewport } from './Viewport';

interface Page {
  editor: WasmEditor;
  refresh: () => void;
  commit: () => void;
  onError: (message: string) => void;
}
export function useStroke<Kind extends string>(
  { active, grab, finish, letGo }: ReturnType<typeof useViewport<Kind | 'draw'>>,
  { editor, refresh, commit, onError }: Page,
) {
  const [isDrawing, setDrawing] = useState(false);
  function press(event: PointerEvent<HTMLElement>, kind: Kind | 'draw', { x, y }: Point) {
    grab(event, kind, x, y);
    setDrawing(true);
  }
  function release() {
    finish();
    setDrawing(false);
  }
  function drop() {
    const stroke = letGo();
    if (stroke && stroke.kind !== 'pan') {
      setDrawing(false);
      try {
        editor.cancel();
        refresh();
      } catch (error) {
        onError(messageOf(error));
      }
    }
    return stroke;
  }
  function draw(event: PointerEvent<HTMLElement>, point: Point, isInstant: boolean, begin: () => void) {
    const stroke = active.current;
    try {
      if (stroke) editor.drag(point.x - stroke.x, point.y - stroke.y);
      else {
        press(event, 'draw', point);
        begin();
      }
      if (event.type === 'pointerup' || isInstant) {
        release();
        commit();
      } else refresh();
    } catch (error) {
      if (stroke && error instanceof Error && error.name === 'ResourceLimit') {
        if (event.type === 'pointerup') {
          release();
          commit();
        }
      } else if (active.current) drop();
      onError(messageOf(error));
    }
  }
  return { isDrawing, press, release, drop, draw };
}
