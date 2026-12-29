import {
  type ComponentProps,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { flushSync } from 'react-dom';
import { LuMinus, LuPlus } from 'react-icons/lu';

import {
  imageCoordinate,
  INITIAL_VIEW,
  initialView,
  levelAfter,
  moveView,
  type Point,
  resizeView,
  type Size,
  zoomAt,
} from './editor/viewport';
import { IconButton } from './IconButton';

const PIXEL = { width: 1, height: 1 };
const GRID_FROM_PX = 8;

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
    setView(initialView(before, size));
    const observer = new ResizeObserver(() => {
      const after = target.getBoundingClientRect();
      flushSync(() => setView((current) => resizeView(before, after, size, current)));
      before = after;
    });
    observer.observe(target);
    return () => observer.disconnect();
  }, [size]);

  const updatePixel = useEffectEvent(() => locate(cursor.current.clientX, cursor.current.clientY));
  useLayoutEffect(() => {
    updatePixel();
  });

  function zoom(step: number, x?: number, y?: number) {
    if (active.current || !viewport.current || !canvas.current) return;
    const next = zoomAt(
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
  function typing(target: EventTarget | null) {
    return (
      !!document.querySelector('dialog[open], [inert]') ||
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
      const step = event.key === '+' ? 1 : event.key === '-' ? -1 : event.key === '1' ? 0 : undefined;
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
      setView(
        moveView(
          event.currentTarget.getBoundingClientRect(),
          size,
          view.zoom,
          event.clientX - stroke.x,
          event.clientY - stroke.y,
        ),
      );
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
    zoom: view.zoom,
    zoomBy: zoom,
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
  'size' | 'cell' | 'zoom' | 'placement' | 'viewport' | 'canvas' | 'handlers'
> {
  children: ReactNode;
}
export function Viewport({ size, cell, zoom, placement, viewport, canvas, handlers, children }: Props) {
  const [width, height] = [cell.width * zoom, cell.height * zoom];
  return (
    <section
      ref={viewport}
      tabIndex={-1}
      aria-label="Viewport"
      className="viewport mx-(--workspace-gap) mt-(--workspace-gap)"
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
  );
}

interface StatusProps extends Pick<ReturnType<typeof useViewport>, 'pixel' | 'zoom' | 'zoomBy'> {
  positionLabel: string;
  hint?: string;
}
export function ViewportStatus({ pixel, zoom, zoomBy, positionLabel, hint }: StatusProps) {
  return (
    <div className="mx-(--workspace-gap) my-[calc(var(--workspace-gap)/2)] grid h-8 grid-cols-[1fr_auto_1fr] items-center tabular-nums narrow:text-[12px] narrow:leading-4">
      <span ref={pixel} aria-label={positionLabel} className="whitespace-nowrap" />
      <span className="col-start-2 text-center text-balance">{hint}</span>
      <div className="col-start-3 flex items-center justify-self-end">
        <IconButton
          label="Zoom out"
          shortcut="-"
          icon={LuMinus}
          disabled={!levelAfter(zoom, -1)}
          onClick={() => zoomBy(-1)}
        />
        <span aria-label="Zoom" className="min-w-[3ch] text-center">
          {zoom}×
        </span>
        <IconButton
          label="Zoom in"
          shortcut="+"
          icon={LuPlus}
          disabled={!levelAfter(zoom, 1)}
          onClick={() => zoomBy(1)}
        />
      </div>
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
