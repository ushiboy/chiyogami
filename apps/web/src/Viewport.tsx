import {
  type ComponentProps,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { flushSync } from 'react-dom';
import { LuZoomIn, LuZoomOut } from 'react-icons/lu';

import {
  grabScrollbar,
  imageCoordinate,
  INITIAL_VIEW,
  initialView,
  levelAfter,
  moveView,
  type Point,
  resizeView,
  scrollbarOf,
  scrollView,
  type Size,
  zoomAt,
} from './editor/viewport';
import { IconButton } from './IconButton';

const PIXEL = { width: 1, height: 1 };
const GRID_FROM_PX = 8;
const ZOOM_KEYS = new Map<string, ZoomStep>([
  ['+', 1],
  ['-', -1],
  ['1', 0],
  ['0', 'reset'],
]);
const AXES = {
  horizontal: { length: 'width', start: 'left', position: 'x', client: 'clientX', inset: 'inset-y-0.5' },
  vertical: { length: 'height', start: 'top', position: 'y', client: 'clientY', inset: 'inset-x-0.5' },
} as const;

type Axis = keyof typeof AXES;
type ZoomStep = number | 'reset';

interface Stroke<Kind> extends Point {
  kind: Kind | 'pan';
  pointer: number;
  target: HTMLElement;
}

interface Page {
  /** The pixels that one step of a point covers. */
  cell?: Size;
  onPointer: (event: PointerEvent<HTMLElement>, point: Point) => void;
  onHover?: (point: Point | undefined) => void;
  onInterrupt: () => void;
  onKeyDown: (event: KeyboardEvent) => void;
}
export function useViewport<Kind extends string>(size: Size, page: Page) {
  const { cell = PIXEL, onPointer, onHover, onInterrupt, onKeyDown } = page;
  const [columns, rows] = [size.width / cell.width, size.height / cell.height];
  const [view, setView] = useState(INITIAL_VIEW);
  const [frame, setFrame] = useState<Size>({ width: 0, height: 0 });
  const offsetAt = useRef<ReturnType<typeof grabScrollbar>>(undefined);
  const pixel = useRef<HTMLSpanElement>(null);
  const viewport = useRef<HTMLElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const active = useRef<Stroke<Kind> | null>(null);
  const cursor = useRef({ clientX: NaN, clientY: NaN, x: 0, y: 0 });
  const composing = useRef(false);
  const space = useRef(false);
  function locate(clientX: number, clientY: number) {
    const box = canvas.current?.getBoundingClientRect();
    if (!box || !pixel.current) return;
    const point = cursor.current;
    point.clientX = clientX;
    point.clientY = clientY;
    point.x = Math.floor(imageCoordinate(clientX, box.left, box.width, columns));
    point.y = Math.floor(imageCoordinate(clientY, box.top, box.height, rows));
    const { x, y } = point;
    const label = x >= 0 && x < columns && y >= 0 && y < rows ? `${x}, ${y}` : '';
    if (pixel.current.textContent === label) return;
    pixel.current.textContent = label;
    onHover?.(label ? { x, y } : undefined);
  }
  useLayoutEffect(() => {
    const target = viewport.current;
    if (!target) return;
    let before = target.getBoundingClientRect();
    setFrame(before);
    setView(initialView(before, size));
    const observer = new ResizeObserver(() => {
      const after = target.getBoundingClientRect();
      offsetAt.current = undefined;
      flushSync(() => {
        setFrame(after);
        setView((current) => resizeView(before, after, size, current));
      });
      before = after;
    });
    observer.observe(target);
    return () => observer.disconnect();
  }, [size]);

  const updatePixel = useEffectEvent(() => locate(cursor.current.clientX, cursor.current.clientY));
  useLayoutEffect(() => {
    updatePixel();
  });

  function zoom(step: ZoomStep, x?: number, y?: number) {
    if (active.current || !viewport.current || !canvas.current) return;
    const next =
      step === 'reset'
        ? initialView(frame, size)
        : zoomAt(
            viewport.current.getBoundingClientRect(),
            canvas.current.getBoundingClientRect(),
            size,
            view.zoom,
            step,
            x,
            y,
          );
    if (next) setView(next);
  }
  function scroll(event: PointerEvent<HTMLElement>, axis: Axis) {
    const { length, start, position, client } = AXES[axis];
    const at = event[client] - event.currentTarget.getBoundingClientRect()[start];
    if (event.type === 'pointerdown') {
      if (active.current || event.button !== 0 || typing(event.target)) return;
      offsetAt.current = grabScrollbar(frame[length], size[length] * view.zoom, view[position], at);
      if (!offsetAt.current) return;
      grab(event, 'pan', 0, 0);
    } else if (active.current?.pointer !== event.pointerId) return;
    if (offsetAt.current) {
      const next = { ...view, [position]: offsetAt.current(at) };
      setView(moveView(frame, size, view.zoom, next.x, next.y));
    }
    if (event.type === 'pointerup') finish();
  }
  function typing(target: EventTarget | null) {
    return (
      !!document.querySelector('dialog[open], [inert]') ||
      composing.current ||
      isInput(target) ||
      isInput(document.activeElement)
    );
  }
  const wheel = useEffectEvent((event: WheelEvent) => {
    event.preventDefault();
    if (typing(event.target)) return;
    const { deltaX, deltaY, clientX, clientY } = event;
    locate(clientX, clientY);
    if (event.ctrlKey || event.metaKey) {
      if (deltaY) zoom(-Math.sign(deltaY), clientX, clientY);
    } else if (!active.current) {
      const [across, down] = event.shiftKey && !deltaX ? [deltaY, 0] : [deltaX, deltaY];
      setView((current) => scrollView(frame, size, current, across, down));
    }
  });
  const keyDown = useEffectEvent((event: KeyboardEvent) => {
    if (event.altKey || event.isComposing || typing(event.target)) return;
    if ((event.key === 'Enter' || event.key === ' ') && (pressable(event.target) || pressable(document.activeElement)))
      return;
    if (event.key === 'Enter' && document.activeElement instanceof HTMLAnchorElement) return;
    if (!event.ctrlKey && !event.metaKey) {
      if (event.key === ' ') {
        event.preventDefault();
        if (!active.current) space.current = true;
        return;
      }
      const step = ZOOM_KEYS.get(event.key);
      if (step !== undefined) {
        event.preventDefault();
        zoom(step);
        return;
      }
    }
    onKeyDown(event);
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
    viewport.current?.addEventListener('wheel', wheel, { passive: false, signal });
    document.addEventListener('keydown', keyDown, { signal });
    document.addEventListener(
      'keyup',
      (event) => {
        if (event.key === ' ') space.current = false;
      },
      { signal },
    );
    window.addEventListener('blur', resetInput, { signal });
    window.addEventListener('scroll', updatePixel, { capture: true, signal });
    return () => controller.abort();
  }, []);

  function grab(event: PointerEvent<HTMLElement>, kind: Kind | 'pan', x: number, y: number) {
    const target = event.target === canvas.current ? canvas.current : event.currentTarget;
    target.setPointerCapture(event.pointerId);
    active.current = { kind, pointer: event.pointerId, target, x, y };
  }
  function finish() {
    const stroke = active.current;
    active.current = null;
    return stroke;
  }
  function letGo() {
    const stroke = finish();
    if (stroke?.target.hasPointerCapture(stroke.pointer)) stroke.target.releasePointerCapture(stroke.pointer);
    return stroke;
  }
  function pointer(event: PointerEvent<HTMLElement>) {
    locate(event.clientX, event.clientY);
    const stroke = active.current;
    const down = event.type === 'pointerdown';
    if (stroke ? stroke.pointer !== event.pointerId || down : !down) return;
    if (down && (event.button === 1 || (event.button === 0 && space.current))) {
      event.preventDefault();
      if (!typing(event.target)) grab(event, 'pan', event.clientX - view.x, event.clientY - view.y);
      return;
    }
    if (stroke?.kind === 'pan') {
      setView(moveView(frame, size, view.zoom, event.clientX - stroke.x, event.clientY - stroke.y));
      if (event.type === 'pointerup') finish();
      return;
    }
    onPointer(event, cursor.current);
  }
  function interrupt(event: PointerEvent<HTMLElement>) {
    if (active.current?.pointer === event.pointerId) onInterrupt();
  }
  function focus() {
    viewport.current?.focus({ preventScroll: true });
  }
  return {
    size,
    cell,
    frame,
    zoom: view.zoom,
    zoomBy: zoom,
    scroll,
    interrupt,
    placement: { width: size.width * view.zoom, height: size.height * view.zoom, left: view.x, top: view.y },
    viewport,
    canvas,
    pixel,
    active,
    composing,
    grab,
    finish,
    letGo,
    focus,
    focusAfterClick(event: MouseEvent) {
      if (event.detail > 0 && pressable(event.target)) focus();
    },
    handlers: {
      onPointerLeave: () => locate(NaN, NaN),
      onPointerDown: pointer,
      onPointerMove: pointer,
      onPointerUp: pointer,
      onPointerCancel: interrupt,
      onLostPointerCapture: interrupt,
    },
  };
}

interface Props extends Pick<
  ReturnType<typeof useViewport>,
  'size' | 'cell' | 'zoom' | 'placement' | 'viewport' | 'canvas' | 'handlers' | 'frame' | 'scroll' | 'interrupt'
> {
  children: ReactNode;
}
export function Viewport({ size, cell, zoom, placement, viewport, canvas, handlers, children, ...bars }: Props) {
  const [width, height] = [cell.width * zoom, cell.height * zoom];
  const id = useId();
  return (
    <div className="mr-[calc(var(--workspace-gap)-var(--scrollbar-size))] mb-[calc(var(--workspace-gap)-var(--scrollbar-size))] ml-(--workspace-gap) grid min-h-0 grid-cols-[minmax(0,1fr)_var(--scrollbar-size)] grid-rows-[minmax(0,1fr)_var(--scrollbar-size)]">
      <section
        ref={viewport}
        id={id}
        tabIndex={-1}
        aria-label="Viewport"
        className="viewport"
        {...handlers}
        onMouseDown={(event) => {
          if (event.button === 1) event.preventDefault();
        }}
      >
        <canvas ref={canvas} aria-label="Canvas" width={size.width} height={size.height} style={placement} />
        {Math.min(width, height) >= GRID_FROM_PX && (
          <div
            aria-hidden="true"
            className="pixel-grid"
            style={{ ...placement, backgroundSize: `${width}px ${height}px` }}
          />
        )}
        {children}
      </section>
      <Scrollbar axis="vertical" controls={id} placement={placement} {...bars} />
      <Scrollbar axis="horizontal" controls={id} placement={placement} {...bars} />
    </div>
  );
}

interface AreaFrameProps extends Pick<ReturnType<typeof useViewport>, 'cell' | 'zoom' | 'placement'> {
  label: string;
  className?: string;
  area: Point & Size;
}
export function AreaFrame({ label, className, area, cell, zoom, placement }: AreaFrameProps) {
  const [width, height] = [cell.width * zoom, cell.height * zoom];
  return (
    <div className="selection-plane" style={placement}>
      <div
        aria-label={label}
        className={className}
        style={{
          left: area.x * width,
          top: area.y * height,
          width: area.width * width,
          height: area.height * height,
        }}
      />
    </div>
  );
}

interface ScrollbarProps extends Pick<Props, 'placement' | 'frame' | 'scroll' | 'interrupt'> {
  axis: Axis;
  controls: string;
}
function Scrollbar({ axis, controls, placement, frame, scroll, interrupt }: ScrollbarProps) {
  const { length, start: side, inset } = AXES[axis];
  const { value, max, thumb, start } = scrollbarOf(frame[length], placement[length], placement[side]);
  const move = (event: PointerEvent<HTMLElement>) => scroll(event, axis);
  return (
    <div
      role="scrollbar"
      aria-label={`Scroll ${axis}ly`}
      aria-orientation={axis}
      aria-controls={controls}
      aria-valuemin={0}
      aria-valuemax={Math.round(max)}
      aria-valuenow={Math.round(value)}
      className="group relative touch-none rounded-full select-none not-empty:bg-black/5"
      onPointerDown={move}
      onPointerMove={move}
      onPointerUp={move}
      onPointerCancel={interrupt}
      onLostPointerCapture={interrupt}
    >
      {max > 0 && (
        <div
          className={`absolute rounded-full bg-accent/60 group-hover:bg-accent/80 group-active:bg-accent ${inset}`}
          style={{ [side]: start, [length]: thumb }}
        />
      )}
    </div>
  );
}

interface StatusProps extends Pick<ReturnType<typeof useViewport>, 'pixel' | 'zoom' | 'zoomBy'> {
  positionLabel: string;
  hint?: string;
}
export function ViewportStatus({ pixel, zoom, zoomBy, positionLabel, hint }: StatusProps) {
  return (
    <div className="mx-(--workspace-gap) grid h-(--status-height) grid-cols-[1fr_auto_1fr] items-center gap-2 tabular-nums narrow:text-[12px] narrow:leading-4">
      <div
        role="group"
        aria-label="Zoom controls"
        className="flex items-center justify-self-start rounded border border-line bg-white"
      >
        <IconButton
          label="Zoom out"
          shortcut="-"
          icon={LuZoomOut}
          disabled={!levelAfter(zoom, -1)}
          onClick={() => zoomBy(-1)}
        />
        <span aria-label="Zoom" className="min-w-[3ch] text-center">
          {zoom}×
        </span>
        <IconButton
          label="Zoom in"
          shortcut="+"
          icon={LuZoomIn}
          disabled={!levelAfter(zoom, 1)}
          onClick={() => zoomBy(1)}
        />
        <button
          title="Reset (0)"
          className="h-8 border-transparent border-l-line bg-transparent px-2 py-0 hover:bg-page active:bg-line"
          onClick={() => zoomBy('reset')}
        >
          Reset
        </button>
      </div>
      <span className="text-center text-balance">{hint}</span>
      <span ref={pixel} aria-label={positionLabel} className="justify-self-end whitespace-nowrap" />
    </div>
  );
}

interface SelectProps extends Omit<ComponentProps<'select'>, 'onChange'> {
  onChoose: (value: string) => void;
  focusViewport: () => void;
}
export function ViewportSelect({ onChoose, focusViewport, ...select }: SelectProps) {
  const isPointed = useRef(false);
  return (
    <select
      {...select}
      onKeyDown={() => (isPointed.current = false)}
      onPointerDown={() => (isPointed.current = true)}
      onChange={(event) => {
        onChoose(event.target.value);
        if (isPointed.current) focusViewport();
      }}
    />
  );
}

function pressable(target: EventTarget | null) {
  return target instanceof Element && target.closest('button, summary');
}

function isInput(target: EventTarget | null) {
  return target instanceof HTMLElement && (target.isContentEditable || target.matches('input, textarea, select'));
}
