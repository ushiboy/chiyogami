import { useRef, useLayoutEffect, useEffectEvent, useState, type PointerEvent } from 'react';

import { messageOf } from './bridge/connectBridge';
import type { WasmEditor } from './editor/core';

const TOOLS = ['pencil', 'eraser', 'line', 'rectangle', 'fill'] as const;

interface Props {
  colors: string[];
  editor: WasmEditor;
  size: number;
  onError: (message: string) => void;
}
export function Workspace({ colors, editor, size, onError }: Props) {
  const [tool, setTool] = useState<(typeof TOOLS)[number]>('pencil');
  const [color, setColor] = useState(1);
  const [history, setHistory] = useState(() => snapshot(editor));
  const active = useRef<{ pointer: number; x: number; y: number } | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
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
      editor.cancel();
      setHistory(snapshot(editor));
      if (canvas.current?.hasPointerCapture(stroke.pointer)) canvas.current.releasePointerCapture(stroke.pointer);
      refresh();
    } catch (error) {
      onError(messageOf(error));
    }
  }
  const escape = useEffectEvent((event: KeyboardEvent) => {
    if (event.key === 'Escape') cancel();
  });
  useLayoutEffect(() => {
    document.addEventListener('keydown', escape);
    return () => document.removeEventListener('keydown', escape);
  }, []);
  function interrupt(event: PointerEvent<HTMLCanvasElement>) {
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

  function pointer(event: PointerEvent<HTMLCanvasElement>) {
    const target = event.currentTarget;
    const id = event.pointerId;
    const stroke = active.current;
    if (
      stroke
        ? stroke.pointer !== id || event.type === 'pointerdown'
        : event.type !== 'pointerdown' || event.button !== 0
    )
      return;
    const box = target.getBoundingClientRect();
    const x = Math.floor(((event.clientX - box.left) * size) / box.width);
    const y = Math.floor(((event.clientY - box.top) * size) / box.height);
    try {
      if (!stroke) {
        target.setPointerCapture(id);
        active.current = { pointer: id, x, y };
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
  return (
    <div className="workspace">
      <aside>
        <div className="history">
          <button disabled={!history.canUndo} onClick={() => change('undo')}>
            Undo
          </button>
          <button disabled={!history.canRedo} onClick={() => change('redo')}>
            Redo
          </button>
        </div>
        {TOOLS.map((name) => (
          <button key={name} aria-pressed={name === tool} onClick={() => setTool(name)}>
            {name[0].toUpperCase() + name.slice(1)}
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
      <canvas
        style={{ width: size * 16, height: size * 16 }}
        aria-label="Canvas"
        width={size}
        height={size}
        ref={canvas}
        onPointerDown={pointer}
        onPointerMove={pointer}
        onPointerUp={pointer}
        onPointerCancel={interrupt}
        onLostPointerCapture={interrupt}
      />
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
