import { useRef, useLayoutEffect, useEffectEvent, useState, type PointerEvent } from 'react';

import { messageOf } from './bridge/connectBridge';
import type { WasmEditor } from './editor/core';
import { imageCoordinate, INITIAL_VIEW, moveView, zoomAt } from './editor/viewport';

const TOOLS = [
  ['pencil', 'Pencil', 'N'],
  ['eraser', 'Eraser', 'Shift+E'],
  ['line', 'Line', 'L'],
  ['rectangle', 'Rectangle', 'U'],
  ['fill', 'Fill', 'Shift+B'],
] as const;

type Tool = (typeof TOOLS)[number][0];

interface Props {
  colors: string[];
  editor: WasmEditor;
  size: number;
  onError: (message: string) => void;
}
export function Workspace({ colors, editor, size, onError }: Props) {
  const [tool, setTool] = useState<Tool>('pencil');
  const [color, setColor] = useState(1);
  const [history, setHistory] = useState(() => snapshot(editor));
  const [view, setView] = useState(INITIAL_VIEW);
  const pixel = useRef<HTMLSpanElement>(null);
  const frame = useRef<HTMLElement>(null);
  const active = useRef<{ kind: 'draw' | 'pan'; pointer: number; x: number; y: number; target: HTMLElement } | null>(
    null,
  );
  const canvas = useRef<HTMLCanvasElement>(null);
  const cursor = useRef({ clientX: NaN, clientY: NaN, x: 0, y: 0 });
  function locate(clientX: number, clientY: number) {
    const box = canvas.current?.getBoundingClientRect();
    if (!box || !pixel.current) return;
    const point = cursor.current;
    point.clientX = clientX;
    point.clientY = clientY;
    point.x = Math.floor(imageCoordinate(clientX, box.left, box.width, size));
    point.y = Math.floor(imageCoordinate(clientY, box.top, box.height, size));
    const { x, y } = point;
    const label = x >= 0 && x < size && y >= 0 && y < size ? `${x}, ${y}` : '';
    if (pixel.current.textContent !== label) pixel.current.textContent = label;
  }
  const updatePixel = useEffectEvent(() => locate(cursor.current.clientX, cursor.current.clientY));
  useLayoutEffect(() => {
    updatePixel();
  });

  useLayoutEffect(() => {
    try {
      paint(canvas.current, editor, 0, 0, size, size);
    } catch (error) {
      onError(messageOf(error));
    }
  }, [editor, size, onError]);
  function cancel() {
    const stroke = active.current;
    if (!stroke) return;
    active.current = null;
    try {
      if (stroke.target.hasPointerCapture(stroke.pointer)) stroke.target.releasePointerCapture(stroke.pointer);
      if (stroke.kind === 'pan') return;
      editor.cancel();
      setHistory(snapshot(editor));
      refresh();
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function zoom(step: number, x?: number, y?: number) {
    if (active.current || !frame.current || !canvas.current) return;
    const next = zoomAt(
      frame.current.getBoundingClientRect(),
      canvas.current.getBoundingClientRect(),
      size,
      view.zoom,
      step,
      x,
      y,
    );
    if (next) setView(next);
  }
  const composing = useRef(false);
  function typing(target: EventTarget | null) {
    return composing.current || isInput(target) || isInput(document.activeElement);
  }
  const wheel = useEffectEvent((event: WheelEvent) => {
    if (!event.ctrlKey && !event.metaKey) return;
    event.preventDefault();
    if (typing(event.target) || !event.deltaY) return;
    locate(event.clientX, event.clientY);
    zoom(-Math.sign(event.deltaY), event.clientX, event.clientY);
  });
  const resize = useEffectEvent(() => {
    if (frame.current) setView(moveView(frame.current.getBoundingClientRect(), size, view.zoom, view.x, view.y));
  });
  const space = useRef(false);
  function selectTool(name: Tool) {
    if (!active.current) setTool(name);
  }
  const keyDown = useEffectEvent((event: KeyboardEvent) => {
    if (event.altKey || event.isComposing || typing(event.target)) return;
    const shortcut = (event.shiftKey ? 'Shift+' : '') + event.key.toUpperCase();
    if (event.ctrlKey || event.metaKey) {
      const action = shortcut === 'Z' ? 'undo' : shortcut === 'Y' || shortcut === 'Shift+Z' ? 'redo' : undefined;
      if (!action) return;
      event.preventDefault();
      if (action === 'undo' ? history.canUndo : history.canRedo) change(action);
      return;
    }
    if (event.key === 'Escape') return cancel();
    const entry = TOOLS.find(([, , key]) => key === shortcut);
    if (entry) {
      event.preventDefault();
      selectTool(entry[0]);
      return;
    }
    if (event.key === ' ') {
      if (event.target instanceof HTMLButtonElement || document.activeElement instanceof HTMLButtonElement) return;
      event.preventDefault();
      if (!active.current) space.current = true;
      return;
    }
    const step = event.key === '+' ? 1 : event.key === '-' ? -1 : event.key === '1' ? 0 : undefined;
    if (step !== undefined) {
      event.preventDefault();
      zoom(step);
    }
  });
  useLayoutEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    function resetInput(event: Event) {
      composing.current = event.type === 'compositionstart';
      space.current = false;
    }
    document.addEventListener('compositionstart', resetInput, { signal });
    document.addEventListener('compositionend', resetInput, { signal });
    frame.current?.addEventListener('wheel', wheel, { passive: false, signal });
    document.addEventListener('keydown', keyDown, { signal });
    document.addEventListener(
      'keyup',
      (event) => {
        if (event.key === ' ') space.current = false;
      },
      { signal },
    );
    window.addEventListener('blur', resetInput, { signal });
    window.addEventListener('resize', resize, { signal });
    window.addEventListener('scroll', updatePixel, { capture: true, signal });
    return () => controller.abort();
  }, []);
  function interrupt(event: PointerEvent<HTMLElement>) {
    if (active.current?.pointer === event.pointerId) cancel();
  }

  function refresh() {
    const [x, y, width, height] = editor.takeDirty();
    if (width) paint(canvas.current, editor, x, y, width, height);
  }

  function change(action: 'commit' | 'undo' | 'redo') {
    if (action === 'commit') active.current = null;
    else if (active.current) return cancel();
    try {
      editor[action]();
      setHistory(snapshot(editor));
      refresh();
      onError('');
    } catch (error) {
      onError(messageOf(error));
    }
  }

  function pointer(event: PointerEvent<HTMLElement>) {
    const surface = canvas.current;
    if (!surface) return;
    locate(event.clientX, event.clientY);
    const id = event.pointerId;
    const stroke = active.current;
    const down = event.type === 'pointerdown';
    if (stroke ? stroke.pointer !== id || down : !down) return;
    const target = event.target === surface ? surface : event.currentTarget;
    if (down && (event.button === 1 || (event.button === 0 && space.current))) {
      event.preventDefault();
      if (typing(event.target)) return;
      target.setPointerCapture(id);
      active.current = { kind: 'pan', pointer: id, target, x: event.clientX - view.x, y: event.clientY - view.y };
      return;
    }
    if (stroke?.kind === 'pan') {
      setView(
        moveView(
          event.currentTarget.getBoundingClientRect(),
          size,
          view.zoom,
          event.clientX - stroke.x,
          event.clientY - stroke.y,
        ),
      );
      if (event.type === 'pointerup') active.current = null;
      return;
    }
    if (down && (target !== surface || event.button !== 0)) return;
    const { x, y } = cursor.current;
    try {
      if (!stroke) {
        target.setPointerCapture(id);
        active.current = { kind: 'draw', target, pointer: id, x, y };
        editor.begin(tool, x, y, color);
        if (tool === 'fill') return change('commit');
        if (!history.canUndo) setHistory({ ...history, canUndo: true });
      } else {
        editor.drag(x - stroke.x, y - stroke.y);
      }
      if (event.type === 'pointerup') change('commit');
      else refresh();
    } catch (error) {
      if (stroke && error instanceof Error && error.name === 'ResourceLimit') {
        if (event.type === 'pointerup') change('commit');
      } else cancel();
      onError(messageOf(error));
    }
  }
  const placement = { width: size * view.zoom, height: size * view.zoom, left: view.x, top: view.y };
  return (
    <div
      className="workspace"
      onClickCapture={(event) => {
        if (event.detail > 0 && event.target instanceof Element && event.target.closest('button')) {
          frame.current?.focus({ preventScroll: true });
        }
      }}
    >
      <aside>
        <div className="history">
          <button disabled={!history.canUndo} onClick={() => change('undo')}>
            Undo
          </button>
          <button disabled={!history.canRedo} onClick={() => change('redo')}>
            Redo
          </button>
        </div>
        {TOOLS.map(([name, label, key]) => (
          <button key={name} aria-pressed={name === tool} onClick={() => selectTool(name)}>
            {label}
            <kbd aria-hidden="true">{key}</kbd>
          </button>
        ))}
        <div className="palette">
          {colors.map((entry, index) => (
            <button
              key={entry}
              aria-label={`Color ${index}`}
              aria-pressed={color === index}
              style={{ backgroundColor: '#' + entry }}
              onClick={() => setColor(index)}
            />
          ))}
        </div>
      </aside>
      <section
        ref={frame}
        tabIndex={-1}
        aria-label="Viewport"
        className="viewport"
        onPointerLeave={() => locate(NaN, NaN)}
        onPointerDown={pointer}
        onPointerMove={pointer}
        onPointerUp={pointer}
        onPointerCancel={interrupt}
        onLostPointerCapture={interrupt}
        onMouseDown={(event) => {
          if (event.button === 1) event.preventDefault();
        }}
      >
        <canvas ref={canvas} aria-label="Canvas" width={size} height={size} style={placement} />
        {view.zoom >= 8 && (
          <div
            aria-hidden="true"
            className="grid"
            style={{ ...placement, backgroundSize: `${view.zoom}px ${view.zoom}px` }}
          />
        )}
      </section>
      <footer>
        <span ref={pixel} aria-label="Pixel" />
        <span aria-label="Zoom">{view.zoom}×</span>
      </footer>
    </div>
  );
}

function paint(
  canvas: HTMLCanvasElement | null,
  editor: WasmEditor,
  x: number,
  y: number,
  width: number,
  height: number,
) {
  const context = canvas?.getContext('2d');
  if (!context) throw new Error('Canvas rendering is unavailable');
  const pixels = editor.rgba(x, y, width, height);
  const data =
    pixels.buffer instanceof ArrayBuffer
      ? new Uint8ClampedArray(pixels.buffer, pixels.byteOffset, pixels.length)
      : new Uint8ClampedArray(pixels);
  context.putImageData(new ImageData(data, width), x, y);
}

function snapshot(editor: WasmEditor) {
  return { revision: editor.revision(), canUndo: editor.canUndo(), canRedo: editor.canRedo() };
}

function isInput(target: EventTarget | null) {
  return target instanceof HTMLElement && (target.isContentEditable || target.matches('input, textarea, select'));
}
