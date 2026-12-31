import { useCallback, useRef, useLayoutEffect, useState, type PointerEvent } from 'react';
import { flushSync } from 'react-dom';
import {
  LuArrowLeft,
  LuArrowRight,
  LuChevronLeft,
  LuChevronRight,
  LuClipboardPaste,
  LuCopy,
  LuFlipHorizontal2,
  LuFlipVertical2,
  LuPlay,
  LuPlus,
  LuRotateCw,
  LuScissors,
  LuSquare,
  LuSquareDashed,
  LuTimer,
  LuTrash2,
} from 'react-icons/lu';
import { tv } from 'tailwind-variants/lite';

import { ConsoleCheck, OutlineMark, TileMarks, useConsoleCheck } from './ConsoleCheck';
import { DuplicateFlippedIcon } from './DuplicateFlippedIcon';
import { DurationDialog } from './DurationDialog';
import { rangeBands } from './editor/bands';
import { type Asset, paint, snapshot, type WasmEditor } from './editor/core';
import { followId } from './editor/followId';
import { areaBetween, ARROWS, clampTo, pasteOrigin, type Point, type Size } from './editor/viewport';
import { downloadBlob, exportStem } from './Files';
import { FrameList } from './FrameList';
import { IconButton } from './IconButton';
import { changeLayer, type LayerAction, layerAfter, Layers } from './Layers';
import { Menu } from './Menu';
import { additionIssue, messageOf } from './messageOf';
import { Palette } from './Palette';
import { BottomPanel, PANEL_SELECT, PanelLayout, type Panels, SidePanel } from './Panels';
import { RangeDialog } from './RangeDialog';
import { SheetDialog } from './SheetDialog';
import { Tabs } from './Tabs';
import { DRAWING_TOOLS, nameOf, pickerTool, pressToolKey, SelectionTools, shortcutOf, type Step, Tools } from './Tools';
import { useFocusAfterDeletion } from './useFocusAfterDeletion';
import { useStroke } from './useStroke';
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
const frameTools = tv({
  base: 'flex-row gap-1 border-r border-line pr-2 closed:hidden',
  variants: { isPlaying: { true: 'invisible' } },
});
const NEW_FRAME_ACTIONS = ['addFrame', 'duplicateFrame', 'duplicateFlippedFrame'] as const;
const FRAME_ACTIONS = [...NEW_FRAME_ACTIONS, 'deleteFrame', 'moveFrameLeft', 'moveFrameRight'] as const;
type RegionAction = (typeof ACTIONS)[number][number][0];
type Tool = (typeof TOOLS)[number][number][0];

type Area = Point & Size & { floating?: true };

type FrameAction = (typeof FRAME_ACTIONS)[number];
type Change = Step | LayerAction | FrameAction;

interface Props {
  onRevision: (revision: bigint, image: string) => void;
  editor: WasmEditor;
  item: Asset;
  chosenConsole: string;
  onChooseConsole: (chosenConsole: string) => void;
  panels: Panels;
  onError: (message: string) => void;
}
export function Workspace({ onRevision, editor, item, chosenConsole, onChooseConsole, panels, onError }: Props) {
  const { id: image, revision: listed } = item;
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
  const [chosenRange, setChosenRange] = useState('');
  const isChosen = ({ name }: { name: string }) => name === chosenRange;
  const chosenBand = bands.find(isChosen);
  const [frameId, setFrameId] = useState(frames[0]);
  const frame = frames.indexOf(frameId);
  const [color, setColor] = useState(colors.length > 1 ? 1 : 0);
  const [lostColors, setLostColors] = useState(0);
  const [dialog, setDialog] = useState<'duration' | 'addRange' | 'editRange' | 'sheet'>();
  if (state.revision < listed) {
    stop();
    if (!editor.keepsColor(color)) setLostColors(lostColors + 1);
    follow('outside', editor.followColor(color));
  }
  const frameList = useRef<HTMLDivElement>(null);
  const frameButtons = useRef<HTMLFieldSetElement>(null);
  const pictureOfFrame = useCallback(
    (id: string) => ({ ...size, pixels: editor.frameRgba(image, state.frames.indexOf(id)) }),
    [editor, image, state, size],
  );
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
      paint(canvas.current, editor.rgba(item.id, shownFrame, 0, 0, size.width, size.height), 0, 0, size.width);
    } catch (error) {
      onError(messageOf(error));
    }
  }, [editor, item, shownFrame, size, canvas, onError]);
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
  function framesChanged() {
    setState(snapshot(editor, image));
    editor.takeDirty(image);
    onError('');
  }
  const hasSeveralFrames = frames.length > 1;
  const isFirstFrame = frame === 0;
  const isLastFrame = frame === frames.length - 1;
  const focusAfterDeletion = useFocusAfterDeletion(() =>
    hasSeveralFrames ? undefined : frameButtons.current?.querySelector('button'),
  );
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
      if (hasSeveralFrames && shortcut === 'P') {
        event.preventDefault();
        if (!event.repeat) (isPlaying ? stop : play)();
        return;
      }
    }
    if (isPlaying) return;
    if (!active.current && !event.shiftKey) {
      if (!modifier && (event.key === ',' || event.key === '.')) {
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
    if (action === 'undo' || action === 'redo') {
      shown = editor[action]();
      followed = editor.followColor(color);
      setArea(undefined);
    } else if (isFrameAction(action)) {
      editor.frame(frameId, action);
      if (addsFrame(action)) shown = frame + 1;
    } else changeLayer(editor, image, action, targetLayer, layerName);
    if (follow(action, followed, shown) === frame) refresh();
    else editor.takeDirty(image);
    onError('');
  }
  function follow(action: Change | 'outside', nextColor: number, shown?: number) {
    const next = snapshot(editor, image);
    const nextFrame = shown ?? followId(frames, frame, next.frames);
    if (next.frames[nextFrame] !== frameId) {
      setFrameId(next.frames[nextFrame]);
      setArea(undefined);
    }
    const isSameList = action !== 'outside' && next.ranges.length === ranges.length;
    const kept = isSameList ? next.ranges[ranges.findIndex(isChosen)] : next.ranges.find(isChosen);
    setChosenRange(kept?.name ?? '');
    if (!kept && dialog === 'editRange') setDialog(undefined);
    setLayer(layerAfter(action, layer, layers, next.layers));
    show(next, nextColor);
    return nextFrame;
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
      if (action === 'add') onError(additionIssue('layer', layers.length, error));
      else onError(addsFrame(action) ? additionIssue('frame', frames.length, error) : messageOf(error));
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
  const opening = (name: typeof dialog) => () => prepareAction(() => setDialog(name));
  const closeDialog = () => setDialog(undefined);
  const exports = [
    { label: 'Export PNG', onChoose: exportPng },
    { label: 'Export sheet…', disabled: !hasSeveralFrames, onChoose: opening('sheet') },
  ];
  const rangeEdits = [
    { label: 'Add range…', disabled: isPlaying, onChoose: opening('addRange') },
    { label: 'Edit range…', disabled: isPlaying || !chosenBand, onChoose: opening('editRange') },
  ];
  return (
    <PanelLayout onClickCapture={surface.focusAfterClick}>
      <Tools {...toolbar}>
        {(area || copySize) && (
          <SelectionTools
            actions={ACTIONS}
            stateOf={(action) => ({ disabled: !enabled(action), onClick: () => region(action) })}
          />
        )}
      </Tools>
      <ViewportStatus {...surface} positionLabel="Pixel" hint={area?.floating && 'Enter to apply · Esc to cancel'} />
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
      <SidePanel
        {...panels.side}
        disabled={isDrawing}
        isDimmed={isPlaying}
        top={
          <Palette
            colors={colors}
            color={color}
            lostColors={lostColors}
            note={
              hasSeveralFrames && (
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
                      <span className="unseen">{hasSeveralFrames ? 'Layers ·' : 'Layers'}</span>{' '}
                      {hasSeveralFrames && <small>all frames</small>}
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
        <div className="flex gap-1 border-l border-line pl-2">
          <IconButton
            label="Previous frame"
            shortcut=","
            icon={LuChevronLeft}
            disabled={isLocked || isFirstFrame}
            onClick={() => chooseFrame(frame - 1)}
          />
          <IconButton
            label={isPlaying ? 'Stop' : 'Play'}
            shortcut="P"
            icon={isPlaying ? LuSquare : LuPlay}
            disabled={isDrawing || !hasSeveralFrames}
            onClick={isPlaying ? stop : play}
          />
          <IconButton
            label="Next frame"
            shortcut="."
            icon={LuChevronRight}
            disabled={isLocked || isLastFrame}
            onClick={() => chooseFrame(frame + 1)}
          />
        </div>
        <div className="border-l border-line pl-2 closed:hidden">
          <ViewportSelect
            aria-label="Range"
            className={PANEL_SELECT}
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
        </div>
        <div className="ml-auto flex items-center gap-2">
          <fieldset ref={frameButtons} disabled={isLocked} className={frameTools({ isPlaying })}>
            <IconButton label="Add frame" icon={LuPlus} onClick={() => change('addFrame')} />
            <IconButton label="Duplicate" icon={LuCopy} onClick={() => change('duplicateFrame')} />
            <IconButton
              label="Duplicate flipped"
              icon={DuplicateFlippedIcon}
              onClick={() => change('duplicateFlippedFrame')}
            />
            <IconButton
              label="Move left"
              icon={LuArrowLeft}
              disabled={isFirstFrame}
              onClick={() => change('moveFrameLeft')}
            />
            <IconButton
              label="Move right"
              icon={LuArrowRight}
              disabled={isLastFrame}
              onClick={() => change('moveFrameRight')}
            />
            <IconButton label="Edit duration…" icon={LuTimer} onClick={opening('duration')} />
            <IconButton
              label="Delete frame"
              icon={LuTrash2}
              disabled={!hasSeveralFrames}
              onClick={(event) => {
                change('deleteFrame');
                focusAfterDeletion(event);
              }}
            />
          </fieldset>
          <div className="relative whitespace-nowrap tabular-nums">
            <span className={isPlaying ? 'invisible' : ''}>
              {frame + 1} of {frames.length}
            </span>
            {isPlaying && (
              <div className="absolute top-1/2 right-0 -translate-y-1/2 text-right leading-4">
                <strong className="block text-[#9b3700]">{`Playing ${playingFrame + 1} / ${frames.length}`}</strong>
                <span>{`Editing frame ${frame + 1}`}</span>
              </div>
            )}
          </div>
          <Menu label="Frames menu" disabled={isDrawing} groups={[rangeEdits, exports]} />
        </div>
        {dialog === 'sheet' && (
          <SheetDialog editor={editor} image={image} frameCount={frames.length} close={closeDialog} />
        )}
        {dialog === 'duration' && (
          <DurationDialog
            key={[...frames, ...bands.map(({ label }) => label)].join()}
            frame={frame}
            durationsMs={durationsMs}
            bands={bands}
            chosenBand={chosenBand}
            editor={editor}
            frames={frames}
            close={closeDialog}
            onChange={framesChanged}
            onError={onError}
          />
        )}
        {(dialog === 'addRange' || dialog === 'editRange') && (
          <RangeDialog
            range={dialog === 'editRange' ? chosenBand : undefined}
            frame={frame}
            editor={editor}
            image={image}
            frames={frames}
            close={closeDialog}
            onChange={(name) => {
              setChosenRange(name);
              framesChanged();
            }}
            onError={onError}
          />
        )}
        <FrameList
          list={frameList}
          frames={frames}
          durationsMs={durationsMs}
          frame={frame}
          playingFrame={playingFrame}
          isSideOpen={panels.side.isOpen}
          bands={bands}
          chosenRange={chosenRange}
          disabled={isLocked}
          pictureOf={pictureOfFrame}
          onChooseFrame={chooseFrame}
          onChooseRange={setChosenRange}
          onError={onError}
        />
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

function addsFrame(action: Change) {
  return NEW_FRAME_ACTIONS.some((entry) => entry === action);
}

function isTransform(action: RegionAction) {
  return action === 'flipX' || action === 'flipY' || action === 'rotateRight';
}
