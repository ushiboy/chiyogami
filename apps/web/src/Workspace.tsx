import { useCallback, useRef, useLayoutEffect, useState, type PointerEvent } from 'react';
import { flushSync } from 'react-dom';
import {
  LuClipboardPaste,
  LuCopy,
  LuFlipHorizontal2,
  LuFlipVertical2,
  LuRotateCw,
  LuScissors,
  LuSquareDashed,
  LuTrash2,
} from 'react-icons/lu';
import { tv } from 'tailwind-variants/lite';

import { ConsoleCheck, OutlineMark, TileMarks, useConsoleCheck } from './ConsoleCheck';
import { bandRows, rangeBands } from './editor/bands';
import { paint, snapshot, type WasmEditor } from './editor/core';
import { areaBetween, ARROWS, clampTo, pasteOrigin, type Point, type Size } from './editor/viewport';
import { downloadBlob, exportStem } from './Files';
import { changeLayer, type LayerAction, layerAfter, Layers } from './Layers';
import { additionIssue, messageOf } from './messageOf';
import { Palette } from './Palette';
import { BottomPanel, KEEPS_SCROLL_WHEN_CLOSED, PanelLayout, type Panels, SidePanel } from './Panels';
import { RangeDialog } from './RangeDialog';
import { reveal } from './reveal';
import { SheetDialog } from './SheetDialog';
import { Tabs } from './Tabs';
import { DRAWING_TOOLS, nameOf, pickerTool, pressToolKey, SelectionTools, shortcutOf, type Step, Tools } from './Tools';
import { useStroke } from './useStroke';
import { useVisiblePictures } from './useVisiblePictures';
import { useViewport, Viewport, ViewportSelect, ViewportStatus } from './Viewport';

const TOOLS = [...DRAWING_TOOLS, [pickerTool('Color picker')], [['select', 'Select', 'R', LuSquareDashed]]] as const;

const ACTIONS = [
  [
    ['cut', 'Cut', 'Ctrl+X', LuScissors],
    ['copy', 'Copy', 'Ctrl+C', LuCopy],
    ['paste', 'Paste', 'Ctrl+V', LuClipboardPaste],
    ['clear', 'Delete', 'Delete', LuTrash2],
  ],
  [
    ['flipX', 'Flip horizontal', '', LuFlipHorizontal2],
    ['flipY', 'Flip vertical', '', LuFlipVertical2],
    ['rotateRight', 'Rotate', '', LuRotateCw],
  ],
] as const;
const frameSettings = tv({
  base: 'contents closed:hidden',
  variants: { isPlaying: { true: '*:invisible' } },
});
const FRAME_ACTIONS = ['addFrame', 'duplicateFrame', 'deleteFrame', 'moveFrameLeft', 'moveFrameRight'] as const;
type RegionAction = (typeof ACTIONS)[number][number][0];
type Tool = (typeof TOOLS)[number][number][0];

type Area = Point & Size & { floating?: true };

type FrameAction = (typeof FRAME_ACTIONS)[number];
type Change = Step | LayerAction | FrameAction | 'duration';

interface Props {
  onRevision: (revision: bigint, image: string) => void;
  editor: WasmEditor;
  image: string;
  chosenConsole: string;
  onChooseConsole: (chosenConsole: string) => void;
  panels: Panels;
  onError: (message: string) => void;
}
export function Workspace({ onRevision, editor, image, chosenConsole, onChooseConsole, panels, onError }: Props) {
  const [size] = useState(() => ({ width: editor.width(image), height: editor.height(image) }));
  const [tool, setTool] = useState<Tool>('pencil');
  const [area, setArea] = useState<Area>();
  const [state, setState] = useState(() => snapshot(editor, image));
  useLayoutEffect(() => onRevision(state.revision, image), [onRevision, state.revision, image]);
  const [layer, setLayer] = useState(0);
  const [playingFrame, setPlayingFrame] = useState<number>();
  const isPlaying = playingFrame !== undefined;
  const { layers, colors, frames, durationsMs, ranges, copySize } = state;
  const bands = rangeBands(ranges, frames);
  const rows = bandRows(bands);
  const frameRow = Math.max(0, ...rows) + 1;
  const [chosenRange, setChosenRange] = useState('');
  const isChosen = ({ name }: { name: string }) => name === chosenRange;
  const chosenBand = bands.find(isChosen);
  const [frameId, setFrameId] = useState(frames[0]);
  const frame = frames.indexOf(frameId);
  const [color, setColor] = useState(colors.length > 1 ? 1 : 0);
  const frameList = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => reveal(frameList.current, frameList.current?.children[frame]), [frame]);
  const pictureOfFrame = useCallback(
    (id: string) => ({ ...size, pixels: editor.frameRgba(image, state.frames.indexOf(id)) }),
    [editor, image, state, size],
  );
  useVisiblePictures(frameList, pictureOfFrame, onError);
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
  const { isDrawing, press, release, drop, draw } = useStroke(surface, { editor, refresh, commit, onError });
  const isLocked = isDrawing || isPlaying;
  const toolbar = {
    tools: TOOLS,
    tool,
    disabled: isPlaying,
    canUndo: !isPlaying && (!!area?.floating || isDrawing || state.canUndo),
    canRedo: !isPlaying && !area?.floating && state.canRedo,
    onSelect: selectTool,
    onStep: change,
  };

  const check = useConsoleCheck(editor, image, frame, state.revision, chosenConsole);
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
    const stroke = drop();
    if (!stroke && area?.floating) {
      editor.cancel();
      refresh();
    }
    if (stroke?.kind !== 'pan') setArea(undefined);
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
    const shortcut = shortcutOf(event);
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
          else if (!event.repeat) commit();
          return;
        }
      }
      const action = nameOf(ACTIONS.flat(), shortcut);
      if (action && enabled(action)) {
        if (action === 'copy' && document.getSelection()?.toString()) return;
        event.preventDefault();
        region(action);
        return;
      }
    }
    if (shortcut === 'Ctrl+A' && !active.current) {
      event.preventDefault();
      selectTool('select');
      setArea({ x: 0, y: 0, ...size });
      return;
    }
    pressToolKey(event, toolbar);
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

  function apply(action: Change, targetLayer = layer, layerName = '') {
    let shown: number | undefined;
    let followed = color;
    if (action === 'duration') {
      if (composing.current || !durationInput.current) return;
      editor.setDuration(frameId, frameId, durationInput.current.valueAsNumber);
    } else if (action === 'undo' || action === 'redo') {
      shown = editor[action]();
      followed = editor.followColor(color);
      setArea(undefined);
    } else if (isFrameAction(action)) {
      editor.frame(frameId, action);
      if (action === 'addFrame' || action === 'duplicateFrame') shown = frame + 1;
    } else changeLayer(editor, image, action, targetLayer, layerName);
    const next = snapshot(editor, image);
    const nextId =
      shown === undefined
        ? (frames.findLast((id, index) => index <= frame && next.frames.includes(id)) ?? next.frames[0])
        : next.frames[shown];
    if (nextId !== frameId) {
      setFrameId(nextId);
      setArea(undefined);
    }
    const kept =
      next.ranges.length === ranges.length ? next.ranges[ranges.findIndex(isChosen)] : next.ranges.find(isChosen);
    setChosenRange(kept?.name ?? '');
    setLayer(layerAfter(action, layer, layers, next.layers));
    show(next, followed);
    if (next.frames[frame] === nextId) refresh();
    else editor.takeDirty(image);
    onError('');
  }
  function change(action: Change, targetLayer?: number) {
    if (action === 'undo' && area?.floating) return cancel();
    if (active.current) {
      if (action === 'undo' || action === 'redo') cancel();
      return;
    }
    try {
      settle();
      apply(action, targetLayer);
    } catch (error) {
      const additions: Partial<Record<Change, [noun: string, count: number]>> = {
        add: ['layer', layers.length],
        addFrame: ['frame', frames.length],
        duplicateFrame: ['frame', frames.length],
      };
      const addition = additions[action];
      onError(addition ? additionIssue(...addition, error) : messageOf(error));
    }
  }
  function colorChanged(index: number) {
    show(snapshot(editor, image), index);
    refresh();
    onError('');
  }
  function show(next: ReturnType<typeof snapshot>, nextColor: number) {
    setColor(Math.min(nextColor, next.colors.length - 1));
    setState(next);
  }

  function pointer(event: PointerEvent<HTMLElement>, point: Point) {
    if (isPlaying) return;
    const stroke = active.current;
    const isOnCanvas = event.target === canvas.current;
    if (!stroke && ((!area?.floating && !isOnCanvas) || event.button !== 0)) return;
    const at = !stroke && isOnCanvas ? clampTo(size, point.x, point.y) : point;
    if (tool !== 'select' && tool !== 'picker') {
      draw(event, at, tool === 'fill', () => editor.begin(image, frame, layer, tool, [at.x, at.y], color));
      return;
    }
    try {
      if (tool === 'picker') {
        setColor(editor.pick(image, frame, at.x, at.y));
        onError('');
        return;
      }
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
  const rangeDialog = { editor, image, frame, frames, onChange: rangeChanged, onOpen: prepareAction, onError };
  return (
    <PanelLayout isPlaying={isPlaying} onClickCapture={surface.focusAfterClick}>
      <Tools {...toolbar}>
        {(area || copySize) && (
          <SelectionTools
            actions={ACTIONS}
            stateOf={(action) => ({ disabled: !enabled(action), onClick: () => region(action) })}
          />
        )}
      </Tools>
      <Viewport {...surface}>
        {check?.outline && !isPlaying && <TileMarks outline={check.outline} size={size} placement={placement} />}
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
      <ViewportStatus {...surface} positionLabel="Pixel" hint={area?.floating && 'Enter to apply · Esc to cancel'} />
      <SidePanel
        {...panels.side}
        disabled={isDrawing}
        isDimmed={isPlaying}
        top={
          <Palette
            colors={colors}
            color={color}
            note={
              hasFrameList && (
                <>
                  {' '}
                  <small>· all frames</small>
                </>
              )
            }
            disabled={isLocked}
            onOpen={prepareAction}
            onSelect={(index) => {
              settle();
              setColor(index);
            }}
            onAdd={(...channels) => {
              editor.appendColor(image, ...channels);
              colorChanged(colors.length);
            }}
            onEdit={(...channels) => {
              editor.setColor(image, color, ...channels);
              colorChanged(color);
            }}
            onDelete={() => {
              editor.deleteColor(image, color);
              colorChanged(editor.followColor(color));
            }}
            onError={onError}
          />
        }
      >
        <Tabs
          label="Layers and console check"
          tabs={[
            {
              name: 'Layers',
              panel: (
                <Layers
                  layers={layers}
                  layer={layer}
                  legend={
                    <>
                      <span className="unseen">{hasFrameList ? 'Layers ·' : 'Layers'}</span>{' '}
                      {hasFrameList && <small>all frames</small>}
                    </>
                  }
                  disabled={isLocked}
                  onSelect={(index) => {
                    settle();
                    setLayer(index);
                  }}
                  onOpen={prepareAction}
                  onChange={change}
                  onEdit={apply}
                  onError={onError}
                />
              ),
            },
            {
              name: 'Console check',
              mark: chosenConsole && (
                <>
                  <span className="unseen">, console chosen</span> <OutlineMark />
                </>
              ),
              panel: (
                <ConsoleCheck
                  chosenConsole={chosenConsole}
                  check={check}
                  disabled={isLocked}
                  onChoose={onChooseConsole}
                  focusViewport={surface.focus}
                />
              ),
            },
          ]}
        />
      </SidePanel>
      <BottomPanel name="Frames" {...panels.bottom} disabled={isDrawing}>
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
              <ViewportSelect
                aria-label="Range"
                className="closed:hidden"
                disabled={isLocked}
                value={chosenRange}
                onChoose={chooseRange}
                focusViewport={surface.focus}
              >
                <option value="">All frames</option>
                {bands.map(({ name }) => (
                  <option key={name} value={name}>
                    {name}
                  </option>
                ))}
              </ViewportSelect>
              {isPlaying && <span>{`Playing ${playingFrame + 1} / ${frames.length}`}</span>}
            </div>
            <div className={frameSettings({ isPlaying })}>
              <RangeDialog
                title="Edit range"
                saveLabel="Save changes"
                range={chosenBand}
                disabled={isLocked || !chosenBand}
                {...rangeDialog}
              />
              <RangeDialog title="Add range" saveLabel="Add range" disabled={isLocked} {...rangeDialog} />
              <form
                className="relative ml-auto flex items-center gap-1.5"
                noValidate
                onSubmit={(event) => {
                  event.preventDefault();
                  change('duration');
                }}
              >
                <label>
                  Duration{' '}
                  <input
                    type="number"
                    className="w-15 [font:inherit]"
                    key={frameId}
                    ref={durationInput}
                    defaultValue={durationMs}
                  />
                </label>
                ms
                <button disabled={isLocked}>Apply</button>
                {isPlaying && (
                  <span className="visible absolute right-0 whitespace-nowrap">{`Editing frame ${frame + 1}`}</span>
                )}
              </form>
            </div>
            <div ref={frameList} className={`frame-list ${KEEPS_SCROLL_WHEN_CLOSED}`}>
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
        <fieldset disabled={isLocked} className="flex-auto flex-row flex-wrap closed:hidden">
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
          <div className="contents closed:hidden">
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
          </div>
          <span>
            {frame + 1} of {frames.length}
          </span>
        </div>
      </BottomPanel>
    </PanelLayout>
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
