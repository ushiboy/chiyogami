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

export const CELL_ACTIONS = [
  [
    ['cut', 'Cut', 'Ctrl+X', LuScissors],
    ['copy', 'Copy', 'Ctrl+C', LuCopy],
    ['paste', 'Paste', 'Ctrl+V', LuClipboardPaste],
    ['clear', 'Delete', 'Delete', LuTrash2],
  ],
] as const;
const TRANSFORMS = [
  ['flipX', 'Flip horizontal', '', LuFlipHorizontal2],
  ['flipY', 'Flip vertical', '', LuFlipVertical2],
  ['rotateRight', 'Rotate', '', LuRotateCw],
] as const;
export const PIXEL_ACTIONS = [...CELL_ACTIONS, TRANSFORMS] as const;
type SelectionAction = (typeof PIXEL_ACTIONS)[number][number][0];

type Area = Point & Size & { floating?: true };

interface Page<Tool> {
  editor: WasmEditor;
  target: readonly [item: string, frame: number | undefined, layer: number];
  /** In the pixels of an image or the cells of a map. */
  size: Size;
  copySize: Size | undefined;
  isLocked: boolean;
  setTool: (tool: Tool | 'select') => void;
  refresh: () => void;
  changed: () => void;
  commit: () => void;
  onError: (message: string) => void;
}
export function useSelection<Tool extends string>(
  { active, composing, viewport, canvas }: ReturnType<typeof useViewport<'draw' | 'select' | 'move'>>,
  { press, release, drop }: ReturnType<typeof useStroke<'select' | 'move'>>,
  { editor, target, size, copySize, isLocked, setTool, refresh, changed, commit, onError }: Page<Tool>,
) {
  const [area, setArea] = useState<Area>();

  function clear() {
    setArea(undefined);
  }
  function clearIfDropped() {
    if (area?.floating && !editor.isFloating()) clear();
  }
  function settle() {
    if (area?.floating) commit();
  }
  function attempt(action: () => void) {
    try {
      action();
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function prepare(action: () => void) {
    if (active.current) return;
    attempt(() => {
      settle();
      action();
    });
  }
  function selectTool(name: Tool) {
    prepare(() => {
      setTool(name);
      if (name !== 'select') clear();
    });
  }
  function absorbs(change: string) {
    const isBusy = !!active.current;
    const cancels = change === 'undo' ? isBusy || !!area?.floating : change === 'redo' && isBusy;
    if (cancels) cancel();
    return cancels || isBusy;
  }
  function cancel() {
    drop();
    if (editor.isFloating()) {
      editor.cancel();
      refresh();
    }
    clear();
  }
  function interrupt() {
    if (drop()?.kind !== 'pan') clear();
  }
  function pressKey(event: KeyboardEvent) {
    if (isLocked || active.current || event.shiftKey) return false;
    const shortcut = shortcutOf(event);
    if (area?.floating) {
      const delta = ARROWS.get(shortcut);
      if (delta || shortcut === 'Enter') {
        event.preventDefault();
        if (delta) move(area.x + delta[0], area.y + delta[1]);
        else if (!event.repeat) attempt(commit);
        return true;
      }
    }
    const action = nameOf(CELL_ACTIONS.flat(), shortcut);
    if (action && isEnabled(action)) {
      if (action === 'copy' && document.getSelection()?.toString()) return true;
      event.preventDefault();
      act(action);
      return true;
    }
    if (shortcut !== 'Ctrl+A') return false;
    event.preventDefault();
    attempt(() => {
      settle();
      setTool('select');
      setArea({ x: 0, y: 0, ...size });
    });
    return true;
  }
  function pointOf(event: PointerEvent<HTMLElement>, point: Point) {
    if (active.current) return point;
    const isOnCanvas = event.target === canvas.current;
    const canPress = isOnCanvas || !!area?.floating;
    if (!canPress || event.button !== 0) return;
    return isOnCanvas ? clampTo(size, point.x, point.y) : point;
  }
  function select(event: PointerEvent<HTMLElement>, point: Point, at: Point) {
    const stroke = active.current;
    attempt(() => {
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
    });
  }
  function stateOf(action: SelectionAction) {
    return { disabled: !isEnabled(action), onClick: () => act(action) };
  }
  function isEnabled(action: SelectionAction) {
    return !isLocked && (action === 'paste' ? !!copySize : !!area && (!area.floating || isTransform(action)));
  }
  function act(action: SelectionAction) {
    if (active.current || composing.current) return;
    attempt(() => {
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
    });
  }
  function move(x: number, y: number) {
    attempt(() => {
      float();
      editor.moveTo(x, y);
      showFloating();
    });
  }
  function float() {
    if (area && !area.floating) editor.selection(...target, 'float', boundsOf(area));
  }
  function showFloating() {
    const [x, y, width, height] = editor.bounds();
    setArea({ x, y, width, height, floating: true });
    setTool('select');
    refresh();
    onError('');
  }
  const hint = area?.floating && 'Enter to apply · Esc to cancel';
  return {
    area,
    hint,
    clear,
    clearIfDropped,
    prepare,
    selectTool,
    absorbs,
    cancel,
    interrupt,
    pressKey,
    pointOf,
    select,
    stateOf,
  };
}

function boundsOf({ x, y, width, height }: Area) {
  return [x, y, width, height];
}

function isTransform(action: SelectionAction) {
  return TRANSFORMS.some(([name]) => name === action);
}
