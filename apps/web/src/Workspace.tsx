import {
  useImperativeHandle,
  type Ref,
  useRef,
  useLayoutEffect,
  useEffectEvent,
  useState,
  type PointerEvent,
} from 'react';

import { messageOf } from './bridge/connectBridge';
import { snapshot, type WasmEditor } from './editor/core';
import { imageCoordinate, INITIAL_VIEW, initialView, moveView, pasteOrigin, zoomAt } from './editor/viewport';

const TOOLS = [
  ['pencil', 'Pencil', 'N'],
  ['eraser', 'Eraser', 'Shift+E'],
  ['line', 'Line', 'L'],
  ['rectangle', 'Rectangle', 'U'],
  ['fill', 'Fill', 'Shift+B'],
  ['select', 'Select', 'R'],
  ['picker', 'Color picker', 'O'],
] as const;

const ACTIONS = [
  ['copy', 'Copy', 'C'],
  ['cut', 'Cut', 'X'],
  ['paste', 'Paste', 'V'],
  ['clear', 'Delete', 'Delete'],
  ['flipX', 'Flip horizontal', ''],
  ['flipY', 'Flip vertical', ''],
  ['rotateRight', 'Rotate', ''],
] as const;
const ARROWS = new Map([
  ['ArrowRight', [1, 0]],
  ['ArrowLeft', [-1, 0]],
  ['ArrowDown', [0, 1]],
  ['ArrowUp', [0, -1]],
]);
type RegionAction = (typeof ACTIONS)[number][0];
type Tool = (typeof TOOLS)[number][0];

type Area = { x: number; y: number; width: number; height: number; floating?: true };

type LayerAction = 'add' | 'delete' | 'up' | 'down' | 'visibility' | 'lock';

interface Props {
  onRevision: (revision: bigint) => void;
  editor: WasmEditor;
  prepare: Ref<() => boolean>;
  onError: (message: string) => void;
}
export function Workspace({ onRevision, editor, prepare, onError }: Props) {
  const [size] = useState(() => ({ width: editor.width(), height: editor.height() }));
  const [tool, setTool] = useState<Tool>('pencil');
  const [area, setArea] = useState<Area>();
  const [copySize, setCopySize] = useState<Pick<Area, 'width' | 'height'>>();
  const [isDrawing, setDrawing] = useState(false);
  const [state, setState] = useState(() => snapshot(editor));
  useLayoutEffect(() => onRevision(state.revision), [onRevision, state.revision]);
  const [layer, setLayer] = useState(0);
  const canUndo = !!area?.floating || isDrawing || state.canUndo;
  const { layers, colors } = state;
  const [color, setColor] = useState(colors.length > 1 ? 1 : 0);
  const rgb = useRef<HTMLInputElement>(null);
  const alpha = useRef<HTMLInputElement>(null);
  function applyColor(action: 'set' | 'append') {
    if (!rgb.current || !alpha.current) return;
    const [r, g, b] = Uint8Array.fromHex(rgb.current.value.slice(1));
    const a = alpha.current.valueAsNumber;
    if (action === 'append') editor.appendColor(r, g, b, a);
    else editor.setColor(color, r, g, b, a);
  }
  const selected = layers[layer];
  const palette = useRef<HTMLDivElement>(null);
  const layerList = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => reveal(palette.current, color), [color]);
  useLayoutEffect(() => reveal(layerList.current, layers.length - 1 - layer), [layer, layers.length]);
  const nameInput = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    if (nameInput.current) nameInput.current.value = selected.name;
  }, [selected.name]);
  const [view, setView] = useState(INITIAL_VIEW);
  const pixel = useRef<HTMLSpanElement>(null);
  const frame = useRef<HTMLElement>(null);
  const active = useRef<{
    kind: 'draw' | 'pan' | 'select' | 'move';
    pointer: number;
    x: number;
    y: number;
    target: HTMLElement;
  } | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const cursor = useRef({ clientX: NaN, clientY: NaN, x: 0, y: 0 });
  function locate(clientX: number, clientY: number) {
    const box = canvas.current?.getBoundingClientRect();
    if (!box || !pixel.current) return;
    const point = cursor.current;
    point.clientX = clientX;
    point.clientY = clientY;
    point.x = Math.floor(imageCoordinate(clientX, box.left, box.width, size.width));
    point.y = Math.floor(imageCoordinate(clientY, box.top, box.height, size.height));
    const { x, y } = point;
    const label = x >= 0 && x < size.width && y >= 0 && y < size.height ? `${x}, ${y}` : '';
    if (pixel.current.textContent !== label) pixel.current.textContent = label;
  }
  useLayoutEffect(() => {
    if (frame.current) setView(initialView(frame.current.getBoundingClientRect(), size));
  }, [size]);

  const updatePixel = useEffectEvent(() => locate(cursor.current.clientX, cursor.current.clientY));
  useLayoutEffect(() => {
    updatePixel();
  });

  useLayoutEffect(() => {
    try {
      paint(canvas.current, editor, 0, 0, size.width, size.height);
    } catch (error) {
      onError(messageOf(error));
    }
  }, [editor, size, onError]);
  function cancel() {
    const stroke = active.current;
    if (!stroke) {
      if (area?.floating) {
        editor.cancel();
        refresh();
      }
      setArea(undefined);
      return;
    }
    active.current = null;
    try {
      if (stroke.target.hasPointerCapture(stroke.pointer)) stroke.target.releasePointerCapture(stroke.pointer);
      if (stroke.kind === 'pan') return;
      if (stroke.kind === 'select' || stroke.kind === 'move') setArea(undefined);
      editor.cancel();
      setDrawing(false);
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
    return (
      !!document.querySelector('dialog[open]') ||
      composing.current ||
      isInput(target) ||
      isInput(document.activeElement)
    );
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
    if (!active.current && finish()) {
      setTool(name);
      if (name !== 'select') setArea(undefined);
    }
  }
  const keyDown = useEffectEvent((event: KeyboardEvent) => {
    if (event.altKey || event.isComposing || typing(event.target)) return;
    if (
      (event.key === 'Enter' || event.key === ' ') &&
      (event.target instanceof HTMLButtonElement || document.activeElement instanceof HTMLButtonElement)
    )
      return;
    const modifier = event.ctrlKey || event.metaKey;
    if (!active.current && !event.shiftKey) {
      if (area?.floating && !modifier) {
        const delta = ARROWS.get(event.key);
        if (delta || event.key === 'Enter') {
          event.preventDefault();
          if (delta) move(area.x + delta[0], area.y + delta[1]);
          else change('commit');
          return;
        }
      }
      const command = ACTIONS.find(([, , key]) =>
        key === 'Delete' ? event.key === key && !modifier : modifier && event.key.toUpperCase() === key,
      );
      if (command && enabled(command[0])) {
        if (command[0] === 'copy' && document.getSelection()?.toString()) return;
        event.preventDefault();
        region(command[0]);
        return;
      }
    }
    const shortcut = (event.shiftKey ? 'Shift+' : '') + event.key.toUpperCase();
    if (modifier) {
      if (shortcut === 'A' && !active.current) {
        event.preventDefault();
        if (!finish()) return;
        setTool('select');
        setArea({ x: 0, y: 0, ...size });
        return;
      }
      const action = shortcut === 'Z' ? 'undo' : shortcut === 'Y' || shortcut === 'Shift+Z' ? 'redo' : undefined;
      if (!action) return;
      event.preventDefault();
      if (action === 'undo' ? canUndo : state.canRedo) change(action);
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

  function showFloating() {
    const [x, y, width, height] = editor.bounds();
    setArea({ x, y, width, height, floating: true });
    setTool('select');
    refresh();
    onError('');
  }
  function beginMove() {
    if (area && !area.floating) editor.selection(layer, 'float', area.x, area.y, area.width, area.height);
  }
  function move(x: number, y: number) {
    try {
      beginMove();
      editor.moveTo(x, y);
      showFloating();
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function enabled(action: RegionAction) {
    return !isDrawing && (action === 'paste' ? !!copySize : !!area && (!area.floating || isTransform(action)));
  }
  function region(action: RegionAction) {
    if (active.current || composing.current) return;
    try {
      if (action === 'paste') {
        if (!copySize || !frame.current || !canvas.current || !finish()) return;
        const origin = pasteOrigin(
          frame.current.getBoundingClientRect(),
          canvas.current.getBoundingClientRect(),
          size,
          copySize,
          area?.x ?? 0,
          area?.y ?? 0,
        );
        editor.paste(layer, ...origin);
        showFloating();
      } else if (area) {
        if (isTransform(action)) {
          beginMove();
          editor.transform(action);
          return showFloating();
        }
        editor.selection(layer, action, area.x, area.y, area.width, area.height);
        if (action === 'copy' || action === 'cut') setCopySize({ width: area.width, height: area.height });
        setState(snapshot(editor));
        refresh();
      }
      onError('');
    } catch (error) {
      onError(messageOf(error));
    }
  }

  useImperativeHandle(prepare, () => () => !active.current && finish());
  function finish() {
    if (!area?.floating) return true;
    try {
      editor.commit();
      setArea(undefined);
      setState(snapshot(editor));
      onError('');
      return true;
    } catch (error) {
      onError(messageOf(error));
      return false;
    }
  }

  function change(action: 'commit' | 'undo' | 'redo' | LayerAction | 'set' | 'append' | 'rename', targetLayer = layer) {
    if (action === 'undo' && area?.floating) return cancel();
    if (action === 'commit') {
      active.current = null;
      setDrawing(false);
    } else if (active.current) {
      if (action === 'undo' || action === 'redo') cancel();
      return;
    }
    if (area?.floating && (!finish() || action === 'commit')) return;
    try {
      if (action === 'set' || action === 'append') applyColor(action);
      else if (action === 'rename') {
        if (composing.current || !nameInput.current) return;
        editor.rename(layer, nameInput.current.value);
      } else if (action === 'commit' || action === 'undo' || action === 'redo') editor[action]();
      else editor.layer(targetLayer, action);
      if (action === 'undo' || action === 'redo' || action === 'commit') setArea(undefined);
      const next = snapshot(editor);
      const retained = next.layers.findIndex((entry) => entry.id === selected.id);
      setLayer(action === 'add' ? layer + 1 : retained < 0 ? Math.max(0, layer - 1) : retained);
      setColor(action === 'append' ? colors.length : Math.min(color, next.colors.length - 1));
      setState(next);
      refresh();
      onError('');
    } catch (error) {
      const message = messageOf(error);
      if ((action === 'set' || action === 'append') && error instanceof Error && error.name === 'InvalidNumber') {
        onError(`Alpha (0–255) — ${message}`);
      } else if (action === 'add') onError(`Cannot add another layer (${layers.length} present) — ${message}`);
      else if (action === 'append') onError(`Cannot add another color (${colors.length} present) — ${message}`);
      else onError(message);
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
    if (down && ((!area?.floating && target !== surface) || event.button !== 0)) return;
    const { x, y } = cursor.current;
    try {
      if (tool === 'select') {
        if (!stroke) {
          const inside = area && x >= area.x && x < area.x + area.width && y >= area.y && y < area.y + area.height;
          if (area?.floating && !inside) return change('commit');
          target.setPointerCapture(id);
          active.current = inside
            ? { kind: 'move', target, pointer: id, x: x - area.x, y: y - area.y }
            : { kind: 'select', target, pointer: id, x, y };
          setDrawing(true);
          if (inside) return;
        }
        if (stroke?.kind === 'move') {
          if (area && (x - stroke.x !== area.x || y - stroke.y !== area.y)) move(x - stroke.x, y - stroke.y);
        } else {
          const start = stroke ?? { x, y };
          const endX = Math.max(0, Math.min(size.width - 1, x));
          const endY = Math.max(0, Math.min(size.height - 1, y));
          setArea({
            x: Math.min(start.x, endX),
            y: Math.min(start.y, endY),
            width: Math.abs(start.x - endX) + 1,
            height: Math.abs(start.y - endY) + 1,
          });
        }
        if (event.type === 'pointerup') {
          active.current = null;
          setDrawing(false);
        }
        return;
      }
      if (!stroke && tool === 'picker') {
        setColor(editor.pick(x, y));
        onError('');
        return;
      }
      if (!stroke) {
        target.setPointerCapture(id);
        active.current = { kind: 'draw', target, pointer: id, x, y };
        editor.begin(layer, tool, x, y, color);
        if (tool === 'fill') return change('commit');
        setDrawing(true);
      } else {
        editor.drag(x - stroke.x, y - stroke.y);
      }
      if (event.type === 'pointerup') change('commit');
      else refresh();
    } catch (error) {
      if (stroke && error instanceof Error && error.name === 'ResourceLimit') {
        if (event.type === 'pointerup') change('commit');
      } else if (active.current) cancel();
      onError(messageOf(error));
    }
  }
  const placement = { width: size.width * view.zoom, height: size.height * view.zoom, left: view.x, top: view.y };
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
          <button disabled={!canUndo} onClick={() => change('undo')}>
            Undo
          </button>
          <button disabled={!state.canRedo} onClick={() => change('redo')}>
            Redo
          </button>
        </div>
        <div className="tools">
          {TOOLS.map(([name, label, key]) => (
            <button key={name} aria-pressed={name === tool} onClick={() => selectTool(name)}>
              {label}
              <kbd aria-hidden="true">{key}</kbd>
            </button>
          ))}
        </div>
        <fieldset className="region-tools" disabled={isDrawing}>
          <legend>Selection tools</legend>
          {ACTIONS.map(([action, label]) => (
            <button key={action} disabled={!enabled(action)} onClick={() => region(action)}>
              {label}
            </button>
          ))}
        </fieldset>
        <fieldset disabled={isDrawing}>
          <legend>Palette</legend>
          <div className="palette" ref={palette}>
            {colors.map((entry, index) => (
              <button
                key={index}
                aria-label={`Color ${index}`}
                aria-pressed={color === index}
                style={{ backgroundColor: '#' + entry }}
                onClick={() => {
                  if (finish()) setColor(index);
                }}
              />
            ))}
          </div>
          {color === 0 && <span>Transparent · fixed</span>}
          <div key={color + ':' + colors[color]}>
            <label>
              RGB
              <input type="color" ref={rgb} defaultValue={'#' + colors[color].slice(0, 6)} />
            </label>
            <label>
              Alpha
              <input type="number" ref={alpha} defaultValue={parseInt(colors[color].slice(6), 16)} />
            </label>
          </div>
          <button disabled={color === 0} onClick={() => change('set')}>
            Apply color
          </button>
          <button onClick={() => change('append')}>Add color</button>
        </fieldset>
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
        <canvas ref={canvas} aria-label="Canvas" width={size.width} height={size.height} style={placement} />
        {view.zoom >= 8 && (
          <div
            aria-hidden="true"
            className="grid"
            style={{ ...placement, backgroundSize: `${view.zoom}px ${view.zoom}px` }}
          />
        )}
        {area && (
          <div className="selection-plane" style={placement}>
            <div
              aria-label="Selection"
              style={{
                left: area.x * view.zoom,
                top: area.y * view.zoom,
                width: area.width * view.zoom,
                height: area.height * view.zoom,
              }}
            />
          </div>
        )}
      </section>
      <aside>
        <fieldset disabled={isDrawing}>
          <legend>Layers</legend>
          <div className="layers" ref={layerList}>
            {layers
              .map((entry, index) => (
                <div key={entry.id}>
                  <button
                    aria-pressed={layer === index}
                    onClick={() => {
                      if (finish()) setLayer(index);
                    }}
                    title={entry.name}
                  >
                    {entry.name}
                  </button>
                  <button
                    aria-label={`Visible — ${entry.name}`}
                    title={entry.visible ? 'Hide' : 'Show'}
                    aria-pressed={entry.visible}
                    onClick={() => change('visibility', index)}
                  >
                    <svg aria-hidden="true" viewBox="0 0 24 24">
                      <path d="M2 12Q12 -3 22 12Q12 27 2 12Z" />
                      {entry.visible ? <circle cx="12" cy="12" r="3" /> : <path d="M3 3L21 21" />}
                    </svg>
                  </button>
                  <button
                    aria-label={`Locked — ${entry.name}`}
                    title={entry.locked ? 'Unlock' : 'Lock'}
                    aria-pressed={entry.locked}
                    onClick={() => change('lock', index)}
                  >
                    <svg aria-hidden="true" viewBox="0 0 24 24">
                      <rect x="5" y="10" width="14" height="11" rx="2" />
                      <path d={entry.locked ? 'M8 10V7a4 4 0 0 1 8 0V10' : 'M8 10V7a4 4 0 0 1 8 0'} />
                    </svg>
                  </button>
                </div>
              ))
              .toReversed()}
          </div>
          <label>
            Layer name
            <input
              key={selected.id}
              defaultValue={selected.name}
              ref={nameInput}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.nativeEvent.isComposing && event.keyCode !== 229) change('rename');
              }}
            />
          </label>
          <button onClick={() => change('rename')}>Rename</button>
          <button disabled={layer === layers.length - 1} onClick={() => change('up')}>
            Move up
          </button>
          <button disabled={layer === 0} onClick={() => change('down')}>
            Move down
          </button>
          <button onClick={() => change('add')}>Add layer</button>
          <button onClick={() => change('delete')}>Delete layer</button>
        </fieldset>
      </aside>
      <footer>
        {area?.floating && <span>Enter to apply · Esc to cancel</span>}
        <span ref={pixel} aria-label="Pixel" />
        <span aria-label="Zoom">{view.zoom}×</span>
      </footer>
    </div>
  );
}

function isTransform(action: RegionAction) {
  return action === 'flipX' || action === 'flipY' || action === 'rotateRight';
}

function reveal(list: HTMLElement | null, index: number) {
  const item = list?.children.item(index);
  if (!item || !list) return;
  const bounds = list.getBoundingClientRect();
  const { top, bottom } = item.getBoundingClientRect();
  if (top < bounds.top) list.scrollTop += top - bounds.top;
  else if (bottom > bounds.bottom) list.scrollTop += bottom - bounds.bottom;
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

function isInput(target: EventTarget | null) {
  return target instanceof HTMLElement && (target.isContentEditable || target.matches('input, textarea, select'));
}
