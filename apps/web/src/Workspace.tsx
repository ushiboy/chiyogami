import { useCallback, useRef, useLayoutEffect, useState, type PointerEvent } from 'react';
import { flushSync } from 'react-dom';

import { bandRows, rangeBands } from './editor/bands';
import { paint, snapshot, type WasmEditor } from './editor/core';
import { pasteOrigin } from './editor/viewport';
import { downloadBlob, exportStem } from './Files';
import { type LayerAction, Layers } from './Layers';
import { messageOf } from './messageOf';
import { RangeDialog } from './RangeDialog';
import { reveal } from './reveal';
import { SheetDialog } from './SheetDialog';
import { useVisiblePictures } from './useVisiblePictures';
import { type Point, useViewport, Viewport } from './Viewport';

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
const FRAME_ACTIONS = ['addFrame', 'duplicateFrame', 'deleteFrame', 'moveFrameLeft', 'moveFrameRight'] as const;
const ARROWS = new Map([
  ['ArrowRight', [1, 0]],
  ['ArrowLeft', [-1, 0]],
  ['ArrowDown', [0, 1]],
  ['ArrowUp', [0, -1]],
]);
type RegionAction = (typeof ACTIONS)[number][0];
type Tool = (typeof TOOLS)[number][0];

type Area = { x: number; y: number; width: number; height: number; floating?: true };

type FrameAction = (typeof FRAME_ACTIONS)[number];
type Change = 'undo' | 'redo' | LayerAction | FrameAction | 'duration' | 'set' | 'append';

interface Props {
  onRevision: (revision: bigint, image: string) => void;
  editor: WasmEditor;
  image: string;
  onError: (message: string) => void;
}
export function Workspace({ onRevision, editor, image, onError }: Props) {
  const [size] = useState(() => ({ width: editor.width(image), height: editor.height(image) }));
  const [tool, setTool] = useState<Tool>('pencil');
  const [area, setArea] = useState<Area>();
  const [copySize, setCopySize] = useState<Pick<Area, 'width' | 'height'>>();
  const [isDrawing, setDrawing] = useState(false);
  const [state, setState] = useState(() => snapshot(editor, image));
  useLayoutEffect(() => onRevision(state.revision, image), [onRevision, state.revision, image]);
  const [layer, setLayer] = useState(0);
  const [playingFrame, setPlayingFrame] = useState<number>();
  const isPlaying = playingFrame !== undefined;
  const isLocked = isDrawing || isPlaying;
  const canUndo = !isPlaying && (!!area?.floating || isDrawing || state.canUndo);
  const canRedo = !isPlaying && !area?.floating && state.canRedo;
  const { layers, colors, frames, durationsMs, ranges } = state;
  const bands = rangeBands(ranges, frames);
  const rows = bandRows(bands);
  const frameRow = Math.max(0, ...rows) + 1;
  const [chosenRange, setChosenRange] = useState('');
  const chosenBand = bands.find(({ name }) => name === chosenRange);
  const [frameId, setFrameId] = useState(frames[0]);
  const frame = frames.indexOf(frameId);
  const [color, setColor] = useState(colors.length > 1 ? 1 : 0);
  const rgb = useRef<HTMLInputElement>(null);
  const alpha = useRef<HTMLInputElement>(null);
  function applyColor(action: 'set' | 'append') {
    if (!rgb.current || !alpha.current) return;
    const [r, g, b] = Uint8Array.fromHex(rgb.current.value.slice(1));
    const a = alpha.current.valueAsNumber;
    if (action === 'append') editor.appendColor(image, r, g, b, a);
    else editor.setColor(image, color, r, g, b, a);
  }
  const selected = layers[layer];
  const palette = useRef<HTMLDivElement>(null);
  const frameList = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => reveal(frameList.current, frame), [frame]);
  const pictureOfFrame = useCallback(
    (id: string) => ({ ...size, pixels: editor.frameRgba(image, state.frames.indexOf(id)) }),
    [editor, image, state, size],
  );
  useVisiblePictures(frameList, pictureOfFrame, onError);
  useLayoutEffect(() => reveal(palette.current, color), [color]);
  const durationInput = useRef<HTMLInputElement>(null);
  const durationMs = durationsMs[frame];
  useLayoutEffect(() => {
    if (durationInput.current) durationInput.current.valueAsNumber = durationMs;
  }, [durationMs]);
  const surface = useViewport<'draw' | 'select' | 'move'>(size, {
    onPointer: pointer,
    onInterrupt: cancel,
    onKeyDown: keyDown,
  });
  const { zoom, placement, viewport, canvas, active, composing } = surface;

  const shownFrame = playingFrame ?? frame;
  useLayoutEffect(() => {
    try {
      paint(canvas.current, editor.rgba(image, shownFrame, 0, 0, size.width, size.height), 0, 0, size.width);
    } catch (error) {
      onError(messageOf(error));
    }
  }, [editor, image, shownFrame, size, canvas, onError]);
  useLayoutEffect(() => {
    if (!isPlaying) return;
    const controller = new AbortController();
    let startedAt: number | undefined;
    let request = requestAnimationFrame(advance);
    function advance(now: number) {
      request = requestAnimationFrame(advance);
      startedAt ??= now;
      const due = editor.frameAt(image, chosenRange || undefined, now - startedAt);
      flushSync(() => setPlayingFrame((current) => (current === undefined ? current : due)));
    }
    document.addEventListener(
      'visibilitychange',
      () => {
        if (document.visibilityState === 'hidden') setPlayingFrame(undefined);
      },
      { signal: controller.signal },
    );
    return () => {
      controller.abort();
      cancelAnimationFrame(request);
    };
  }, [editor, image, isPlaying, chosenRange]);
  function play() {
    prepareAction(() => setPlayingFrame(editor.frameAt(image, chosenRange || undefined, 0)));
  }
  function stop() {
    setPlayingFrame(undefined);
  }
  function cancel() {
    const stroke = surface.letGo();
    if (!stroke) {
      if (area?.floating) {
        editor.cancel();
        refresh();
      }
      setArea(undefined);
      return;
    }
    if (stroke.kind === 'pan') return;
    try {
      if (stroke.kind === 'select' || stroke.kind === 'move') setArea(undefined);
      editor.cancel();
      setDrawing(false);
      refresh();
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function chooseFrame(position: number) {
    if (position === frame || !frames[position]) return;
    prepareAction(() => {
      setArea(undefined);
      setFrameId(frames[position]);
    });
  }
  function chooseRange(name: string) {
    setChosenRange(name);
    const list = frameList.current;
    if (!list) return;
    const first = bands.find((band) => band.name === name)?.first ?? 0;
    const [origin, start] = [0, first].map((index) => list.children[index].getBoundingClientRect().left);
    list.scrollLeft = start - origin;
  }
  const isRangeListPointed = useRef(false);
  function rangeChanged(name: string) {
    setChosenRange(name);
    setState(snapshot(editor, image));
    editor.takeDirty(image);
    onError('');
  }
  const hasFrameList = frames.length > 1;
  function selectTool(name: Tool) {
    if (active.current) return;
    settle();
    setTool(name);
    if (name !== 'select') setArea(undefined);
  }
  function keyDown(event: KeyboardEvent) {
    const modifier = event.ctrlKey || event.metaKey;
    const shortcut = (event.shiftKey ? 'Shift+' : '') + event.key.toUpperCase();
    if (!modifier) {
      if (event.key === 'Escape') {
        if (!event.repeat) (isPlaying ? stop : cancel)();
        return;
      }
      if (hasFrameList && shortcut === 'P') {
        event.preventDefault();
        if (!event.repeat) (isPlaying ? stop : play)();
        return;
      }
    }
    if (isPlaying) return;
    if (!active.current && !event.shiftKey) {
      if (!modifier && hasFrameList && (event.key === ',' || event.key === '.')) {
        event.preventDefault();
        chooseFrame(frame + (event.key === ',' ? -1 : 1));
        return;
      }
      if (area?.floating && !modifier) {
        const delta = ARROWS.get(event.key);
        if (delta || event.key === 'Enter') {
          event.preventDefault();
          if (delta) move(area.x + delta[0], area.y + delta[1]);
          else commit();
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
    if (modifier) {
      if (shortcut === 'A' && !active.current) {
        event.preventDefault();
        selectTool('select');
        setArea({ x: 0, y: 0, ...size });
        return;
      }
      const action = shortcut === 'Z' ? 'undo' : shortcut === 'Y' || shortcut === 'Shift+Z' ? 'redo' : undefined;
      if (!action) return;
      event.preventDefault();
      if (action === 'undo' ? canUndo : canRedo) change(action);
      return;
    }
    const entry = TOOLS.find(([, , key]) => key === shortcut);
    if (entry) {
      event.preventDefault();
      selectTool(entry[0]);
    }
  }

  function refresh() {
    const [x, y, width, height] = editor.takeDirty(image);
    if (width) paint(canvas.current, editor.rgba(image, frame, x, y, width, height), x, y, width);
  }

  function showFloating() {
    const [x, y, width, height] = editor.bounds();
    setArea({ x, y, width, height, floating: true });
    setTool('select');
    refresh();
    onError('');
  }
  function beginMove() {
    if (area && !area.floating) editor.selection(image, frame, layer, 'float', selectionBounds(area));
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
    return !isLocked && (action === 'paste' ? !!copySize : !!area && (!area.floating || isTransform(action)));
  }
  function region(action: RegionAction) {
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
        editor.paste(image, frame, layer, ...origin);
        showFloating();
      } else if (area) {
        if (isTransform(action)) {
          beginMove();
          editor.transform(action);
          return showFloating();
        }
        editor.selection(image, frame, layer, action, selectionBounds(area));
        if (action === 'copy' || action === 'cut') setCopySize({ width: area.width, height: area.height });
        setState(snapshot(editor, image));
        refresh();
      }
      onError('');
    } catch (error) {
      onError(messageOf(error));
    }
  }

  function prepareAction(action: () => void) {
    if (active.current) return;
    stop();
    try {
      settle();
      action();
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function exportPng() {
    prepareAction(() => {
      const blob = new Blob([new Uint8Array(editor.png(image, frame))], { type: 'image/png' });
      downloadBlob(blob, exportStem(editor, image) + '.png');
      onError('');
    });
  }
  function settle() {
    if (area?.floating) commit();
  }
  function commit() {
    editor.commit();
    setArea(undefined);
    setState(snapshot(editor, image));
    refresh();
    onError('');
  }
  function release() {
    surface.finish();
    setDrawing(false);
  }

  function change(action: Change, targetLayer = layer, layerName = '') {
    if (action === 'undo' && area?.floating) return cancel();
    if (active.current) {
      if (action === 'undo' || action === 'redo') cancel();
      return;
    }
    try {
      settle();
      let shown: number | undefined;
      if (action === 'set' || action === 'append') applyColor(action);
      else if (action === 'rename') {
        if (composing.current) return;
        editor.rename(image, targetLayer, layerName);
      } else if (action === 'duration') {
        if (composing.current || !durationInput.current) return;
        editor.setDuration(frameId, durationInput.current.valueAsNumber);
      } else if (action === 'undo' || action === 'redo') {
        shown = editor[action]();
        setArea(undefined);
      } else if (isFrameAction(action)) {
        editor.frame(frameId, action);
        if (action === 'addFrame' || action === 'duplicateFrame') shown = frame + 1;
      } else editor.layer(image, targetLayer, action);
      const next = snapshot(editor, image);
      const nextId =
        shown === undefined
          ? (frames.findLast((id, index) => index <= frame && next.frames.includes(id)) ?? next.frames[0])
          : next.frames[shown];
      if (nextId !== frameId) {
        setFrameId(nextId);
        setArea(undefined);
      }
      const isChosen = ({ name }: { name: string }) => name === chosenRange;
      const kept =
        next.ranges.length === ranges.length ? next.ranges[ranges.findIndex(isChosen)] : next.ranges.find(isChosen);
      setChosenRange(kept?.name ?? '');
      const retained = next.layers.findIndex((entry) => entry.id === selected.id);
      setLayer(action === 'add' ? layer + 1 : retained < 0 ? Math.max(0, layer - 1) : retained);
      setColor(action === 'append' ? colors.length : Math.min(color, next.colors.length - 1));
      setState(next);
      if (next.frames[frame] === nextId) refresh();
      else editor.takeDirty(image);
      onError('');
    } catch (error) {
      const message = messageOf(error);
      const additions: Partial<Record<Change, string>> = {
        add: `layer (${layers.length} present)`,
        append: `color (${colors.length} present)`,
        addFrame: `frame (${frames.length} present)`,
        duplicateFrame: `frame (${frames.length} present)`,
      };
      if ((action === 'set' || action === 'append') && error instanceof Error && error.name === 'InvalidNumber') {
        onError(`Alpha (0–255) — ${message}`);
      } else onError(additions[action] ? `Cannot add another ${additions[action]} — ${message}` : message);
    }
  }

  function pointer(event: PointerEvent<HTMLElement>, point: Point) {
    if (isPlaying) return;
    const stroke = active.current;
    const isOnCanvas = event.target === canvas.current;
    if (!stroke && ((!area?.floating && !isOnCanvas) || event.button !== 0)) return;
    const isCanvasPress = !stroke && isOnCanvas;
    const x = isCanvasPress ? clamp(point.x, size.width) : point.x;
    const y = isCanvasPress ? clamp(point.y, size.height) : point.y;
    try {
      if (tool === 'select') {
        if (!stroke) {
          const inside = area && x >= area.x && x < area.x + area.width && y >= area.y && y < area.y + area.height;
          if (area?.floating && !inside) return commit();
          if (inside) surface.grab(event, 'move', point.x - area.x, point.y - area.y);
          else surface.grab(event, 'select', x, y);
          setDrawing(true);
          if (inside) return;
        }
        if (stroke?.kind === 'move') {
          if (area && (x - stroke.x !== area.x || y - stroke.y !== area.y)) move(x - stroke.x, y - stroke.y);
        } else {
          const start = stroke ?? { x, y };
          const endX = clamp(x, size.width);
          const endY = clamp(y, size.height);
          setArea({
            x: Math.min(start.x, endX),
            y: Math.min(start.y, endY),
            width: Math.abs(start.x - endX) + 1,
            height: Math.abs(start.y - endY) + 1,
          });
        }
        if (event.type === 'pointerup') release();
        return;
      }
      if (!stroke && tool === 'picker') {
        setColor(editor.pick(image, frame, x, y));
        onError('');
        return;
      }
      if (!stroke) {
        surface.grab(event, 'draw', x, y);
        editor.begin(image, frame, layer, tool, [x, y], color);
        setDrawing(true);
      } else {
        editor.drag(x - stroke.x, y - stroke.y);
      }
      if (event.type === 'pointerup' || tool === 'fill') {
        release();
        commit();
      } else refresh();
    } catch (error) {
      if (stroke && error instanceof Error && error.name === 'ResourceLimit') {
        if (event.type === 'pointerup') {
          release();
          commit();
        }
      } else if (active.current) cancel();
      onError(messageOf(error));
    }
  }
  const rangeDialog = { editor, image, frame, frames, onChange: rangeChanged, onOpen: prepareAction };
  const sharedNote = hasFrameList && (
    <>
      {' '}
      <small>· all frames</small>
    </>
  );
  return (
    <div className={isPlaying ? 'workspace playing' : 'workspace'} onClickCapture={surface.focusAfterClick}>
      <aside>
        <div className="history">
          <button disabled={!canUndo} onClick={() => change('undo')}>
            Undo
          </button>
          <button disabled={!canRedo} onClick={() => change('redo')}>
            Redo
          </button>
        </div>
        <div className="tools">
          {TOOLS.map(([name, label, key]) => (
            <button key={name} aria-pressed={name === tool} disabled={isPlaying} onClick={() => selectTool(name)}>
              {label}
              <kbd aria-hidden="true">{key}</kbd>
            </button>
          ))}
        </div>
        <fieldset className="region-tools" disabled={isLocked}>
          <legend>Selection tools</legend>
          {ACTIONS.map(([action, label]) => (
            <button key={action} disabled={!enabled(action)} onClick={() => region(action)}>
              {label}
            </button>
          ))}
        </fieldset>
        <fieldset disabled={isLocked}>
          <legend>
            Palette
            {sharedNote}
          </legend>
          <div className="palette" ref={palette}>
            {colors.map((entry, index) => (
              <button
                key={index}
                aria-label={`Color ${index}`}
                aria-pressed={color === index}
                style={{ backgroundColor: '#' + entry }}
                onClick={() => {
                  settle();
                  setColor(index);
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
      <Viewport {...surface}>
        {area && (
          <div className="selection-plane" style={placement}>
            <div
              aria-label="Selection"
              style={{
                left: area.x * zoom,
                top: area.y * zoom,
                width: area.width * zoom,
                height: area.height * zoom,
              }}
            />
          </div>
        )}
      </Viewport>
      <aside>
        <Layers
          layers={layers}
          layer={layer}
          note={sharedNote}
          disabled={isLocked}
          onSelect={(index) => {
            settle();
            setLayer(index);
          }}
          onChange={change}
        />
      </aside>
      <section className="frames" aria-label="Frames">
        <strong>Frames</strong>
        {hasFrameList && (
          <>
            <div className="playback">
              <button
                aria-label="Previous frame"
                disabled={isLocked || frame === 0}
                onClick={() => chooseFrame(frame - 1)}
              >
                ◀
              </button>
              <button className="play" disabled={isDrawing} onClick={isPlaying ? stop : play}>
                {isPlaying ? (
                  <>
                    <span aria-hidden="true">■</span> Stop
                  </>
                ) : (
                  'Play'
                )}
              </button>
              <button
                aria-label="Next frame"
                disabled={isLocked || frame === frames.length - 1}
                onClick={() => chooseFrame(frame + 1)}
              >
                ▶
              </button>
              <select
                aria-label="Range"
                disabled={isLocked}
                value={chosenRange}
                onKeyDown={() => (isRangeListPointed.current = false)}
                onPointerDown={() => (isRangeListPointed.current = true)}
                onChange={(event) => {
                  chooseRange(event.target.value);
                  if (isRangeListPointed.current) surface.focus();
                }}
              >
                <option value="">All frames</option>
                {bands.map(({ name }) => (
                  <option key={name} value={name}>
                    {name}
                  </option>
                ))}
              </select>
              {isPlaying && <span>{`Playing ${playingFrame + 1} / ${frames.length}`}</span>}
            </div>
            <RangeDialog
              title="Edit range"
              saveLabel="Save changes"
              range={chosenBand}
              disabled={isLocked || !chosenBand}
              {...rangeDialog}
            />
            <RangeDialog title="Add range" saveLabel="Add range" disabled={isLocked} {...rangeDialog} />
            <form
              noValidate
              onSubmit={(event) => {
                event.preventDefault();
                change('duration');
              }}
            >
              <label>
                Duration <input type="number" key={frameId} ref={durationInput} defaultValue={durationMs} />
              </label>
              ms
              <button disabled={isLocked}>Apply</button>
              {isPlaying && <span className="editing">{`Editing frame ${frame + 1}`}</span>}
            </form>
            <div ref={frameList} className="frame-list">
              {frames.map((id, index) => (
                <button
                  key={id}
                  style={{ gridRow: frameRow }}
                  aria-pressed={id === frameId}
                  aria-label={`Frame ${index + 1}`}
                  data-playing={index === playingFrame || undefined}
                  title={`${durationsMs[index]} ms`}
                  disabled={isLocked}
                  onClick={() => chooseFrame(index)}
                >
                  <canvas aria-hidden="true" data-picture={id} width={0} height={0} />
                  {`${index + 1} · ${durationsMs[index]} ms`}
                </button>
              ))}
              {bands.map(({ name, first, last, label }, index) => (
                <button
                  key={name}
                  className="band"
                  title={label}
                  style={{ gridRow: rows[index], gridColumn: `${first + 1} / ${last + 2}` }}
                  aria-pressed={name === chosenRange}
                  disabled={isLocked}
                  onClick={() => setChosenRange(name === chosenRange ? '' : name)}
                >
                  <span>{label}</span>
                </button>
              ))}
            </div>
          </>
        )}
        <fieldset disabled={isLocked}>
          <button onClick={() => change('addFrame')}>Add frame</button>
          <button onClick={() => change('duplicateFrame')}>Duplicate</button>
          {hasFrameList && (
            <>
              <button disabled={frame === 0} onClick={() => change('moveFrameLeft')}>
                Move left
              </button>
              <button disabled={frame === frames.length - 1} onClick={() => change('moveFrameRight')}>
                Move right
              </button>
              <button onClick={() => change('deleteFrame')}>Delete frame</button>
            </>
          )}
        </fieldset>
        <div className="count">
          <button disabled={isDrawing} onClick={exportPng}>
            Export PNG
          </button>
          {hasFrameList && (
            <SheetDialog
              editor={editor}
              image={image}
              frameCount={frames.length}
              disabled={isDrawing}
              onOpen={prepareAction}
            />
          )}
          <span>
            {frame + 1} of {frames.length}
          </span>
        </div>
      </section>
      <footer>
        {area?.floating && <span>Enter to apply · Esc to cancel</span>}
        <span ref={surface.pixel} aria-label="Pixel" />
        <span aria-label="Zoom">{zoom}×</span>
      </footer>
    </div>
  );
}

function selectionBounds({ x, y, width, height }: Area) {
  return [x, y, width, height];
}

function isFrameAction(action: Change): action is FrameAction {
  return FRAME_ACTIONS.some((entry) => entry === action);
}

function isTransform(action: RegionAction) {
  return action === 'flipX' || action === 'flipY' || action === 'rotateRight';
}

function clamp(position: number, length: number) {
  return Math.max(0, Math.min(length - 1, position));
}
