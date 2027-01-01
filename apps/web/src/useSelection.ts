import { type PointerEvent, useState } from 'react';
import {
  LuClipboardPaste,
  LuCopy,
  LuFlipHorizontal2,
  LuFlipVertical2,
  LuRotateCw,
  LuScissors,
  LuTrash2,
} from 'react-icons/lu';

import type { WasmEditor } from './editor/core';
import { areaBetween, ARROWS, clampTo, pasteOrigin, type Point, type Size } from './editor/viewport';
import { messageOf } from './messageOf';
import { nameOf, shortcutOf } from './Tools';
import type { useStroke } from './useStroke';
import type { useViewport } from './Viewport';

const TRANSFORMS = [
  ['flipX', 'Flip horizontal', '', LuFlipHorizontal2],
  ['flipY', 'Flip vertical', '', LuFlipVertical2],
  ['rotateRight', 'Rotate', '', LuRotateCw],
] as const;
export const SELECTION_ACTIONS = [
  [
    ['cut', 'Cut', 'Ctrl+X', LuScissors],
    ['copy', 'Copy', 'Ctrl+C', LuCopy],
    ['paste', 'Paste', 'Ctrl+V', LuClipboardPaste],
    ['clear', 'Delete', 'Delete', LuTrash2],
  ],
  TRANSFORMS,
] as const;
type SelectionAction = (typeof SELECTION_ACTIONS)[number][number][0];

type Area = Point & Size & { floating?: true };

interface Page {
  editor: WasmEditor;
  target: readonly [image: string, frame: number, layer: number];
  size: Size;
  copySize: Size | undefined;
  isLocked: boolean;
  chooseSelect: () => void;
  refresh: () => void;
  changed: () => void;
  commit: () => void;
  onError: (message: string) => void;
}
export function useSelection(
  { active, composing, viewport, canvas }: ReturnType<typeof useViewport<'draw' | 'select' | 'move'>>,
  { press, release, drop }: ReturnType<typeof useStroke<'select' | 'move'>>,
  { editor, target, size, copySize, isLocked, chooseSelect, refresh, changed, commit, onError }: Page,
) {
  const [area, setArea] = useState<Area>();

  function clear() {
    setArea(undefined);
  }
  function settle() {
    if (area?.floating) commit();
  }
  function cancel() {
    const stroke = drop();
    if (!stroke && area?.floating) {
      editor.cancel();
      refresh();
    }
    if (stroke?.kind !== 'pan') clear();
  }
  function pressKey(event: KeyboardEvent) {
    if (active.current || event.shiftKey) return false;
    const shortcut = shortcutOf(event);
    if (area?.floating) {
      const delta = ARROWS.get(shortcut);
      if (delta || shortcut === 'Enter') {
        event.preventDefault();
        if (delta) move(area.x + delta[0], area.y + delta[1]);
        else if (!event.repeat) commit();
        return true;
      }
    }
    const action = nameOf(SELECTION_ACTIONS.flat(), shortcut);
    if (action && isEnabled(action)) {
      if (action === 'copy' && document.getSelection()?.toString()) return true;
      event.preventDefault();
      act(action);
      return true;
    }
    if (shortcut !== 'Ctrl+A') return false;
    event.preventDefault();
    settle();
    chooseSelect();
    setArea({ x: 0, y: 0, ...size });
    return true;
  }
  function select(event: PointerEvent<HTMLElement>, point: Point, at: Point) {
    const stroke = active.current;
    try {
      if (!stroke) {
        const { x, y } = at;
        const inside = area && x >= area.x && x < area.x + area.width && y >= area.y && y < area.y + area.height;
        if (area?.floating && !inside) return commit();
        if (inside) return press(event, 'move', { x: point.x - area.x, y: point.y - area.y });
        press(event, 'select', at);
      }
      if (stroke?.kind === 'move') {
        const [x, y] = [at.x - stroke.x, at.y - stroke.y];
        if (area && (x !== area.x || y !== area.y)) move(x, y);
      } else setArea(areaBetween(stroke ?? at, clampTo(size, at.x, at.y)));
      if (event.type === 'pointerup') release();
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function stateOf(action: SelectionAction) {
    return { disabled: !isEnabled(action), onClick: () => act(action) };
  }
  function isEnabled(action: SelectionAction) {
    return !isLocked && (action === 'paste' ? !!copySize : !!area && (!area.floating || isTransform(action)));
  }
  function act(action: SelectionAction) {
    if (active.current || composing.current) return;
    try {
      if (action === 'paste') {
        if (!copySize || !viewport.current || !canvas.current) return;
        settle();
        const origin = pasteOrigin(
          viewport.current.getBoundingClientRect(),
          canvas.current.getBoundingClientRect(),
          size,
          copySize,
          area?.x ?? 0,
          area?.y ?? 0,
        );
        editor.paste(...target, ...origin);
        showFloating();
      } else if (area) {
        if (isTransform(action)) {
          float();
          editor.transform(action);
          return showFloating();
        }
        editor.selection(...target, action, boundsOf(area));
        changed();
      }
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function move(x: number, y: number) {
    try {
      float();
      editor.moveTo(x, y);
      showFloating();
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function float() {
    if (area && !area.floating) editor.selection(...target, 'float', boundsOf(area));
  }
  function showFloating() {
    const [x, y, width, height] = editor.bounds();
    setArea({ x, y, width, height, floating: true });
    chooseSelect();
    refresh();
    onError('');
  }
  return { area, clear, settle, cancel, pressKey, select, stateOf };
}

function boundsOf({ x, y, width, height }: Area) {
  return [x, y, width, height];
}

function isTransform(action: SelectionAction) {
  return TRANSFORMS.some(([name]) => name === action);
}
