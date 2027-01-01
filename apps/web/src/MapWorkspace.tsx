import { type PointerEvent, useLayoutEffect, useState } from 'react';
import { Link } from 'react-router';

import { counted, type Asset, itemSnapshot, paint, type WasmEditor } from './editor/core';
import { areaBetween, type Point, type Size } from './editor/viewport';
import { pathOf } from './ItemList';
import { changeLayer, type LayerAction, layerAfter, Layers } from './Layers';
import { MapExportDialog } from './MapExportDialog';
import { Menu } from './Menu';
import { additionIssue, messageOf } from './messageOf';
import { BottomPanel, PANEL_SELECT, PanelLayout, type Panels, SidePanel } from './Panels';
import { PictureCanvas } from './PictureCanvas';
import { TileSheet, type ChosenTiles } from './TileSheet';
import { DRAWING_TOOLS, pickerTool, pressToolKey, SELECT_TOOL, SelectionTools, type Step, Tools } from './Tools';
import { CELL_ACTIONS, useSelection } from './useSelection';
import { useStroke } from './useStroke';
import { AreaFrame, useViewport, Viewport, ViewportSelect, ViewportStatus } from './Viewport';

const TOOLS = [...DRAWING_TOOLS, [pickerTool('Tile picker')], [SELECT_TOOL]] as const;
type Tool = (typeof TOOLS)[number][number][0];
const ONE_TILE_TOOLS: Tool[] = ['line', 'rectangle', 'fill'];
const FIRST_TILE = { from: { x: 0, y: 0 }, to: { x: 0, y: 0 } };
const CHOSEN_PICTURE = { width: 64, height: 64 };

interface Props {
  onRevision: (revision: bigint, map: string) => void;
  editor: WasmEditor;
  items: Asset[];
  item: Asset;
  panels: Panels;
  onError: (message: string) => void;
}
export function MapWorkspace({ onRevision, editor, items, item, panels, onError }: Props) {
  const { id: map, revision: listed, pixels } = item;
  const [{ columns, rows, tile, size }] = useState(() => layoutOf(editor, map));
  const [isExporting, setExporting] = useState(false);
  const images = items.filter(({ kind, id }) => kind === 'image' && hasTilesOf(editor, id, tile));
  const [choice, setChosen] = useState<ChosenTiles>();
  const source = images.find(({ id }) => id === choice?.image.id) ?? images[0];
  const { from, to } = choice && choice.image.id === source?.id ? choice : FIRST_TILE;
  const chosen = source && { image: source, from, to };
  const block = chosen && areaBetween(chosen.from, chosen.to);
  const hasManyTiles = !!block && block.width * block.height > 1;
  const [tool, setTool] = useState<Tool>('pencil');
  const [hovered, setHovered] = useState<Point>();
  const [state, setState] = useState(() => itemSnapshot(editor, map));
  useLayoutEffect(() => onRevision(state.revision, map), [onRevision, state.revision, map]);
  const [layer, setLayer] = useState(0);
  const { layers, copySize } = state;
  const surface = useViewport<'draw' | 'select' | 'move'>(size, {
    cell: tile,
    onPointer: pointer,
    onHover: setHovered,
    onInterrupt: () => selection.interrupt(),
    onKeyDown: keyDown,
  });
  const { canvas } = surface;
  const stroke = useStroke(surface, { editor, refresh, commit, onError });
  const { isDrawing, draw } = stroke;
  const selection = useSelection<Tool>(surface, stroke, {
    editor,
    target: [map, undefined, layer],
    size: { width: columns, height: rows },
    copySize,
    isLocked: isDrawing || !chosen,
    setTool,
    refresh,
    changed,
    commit,
    onError,
  });
  const { area, cancel } = selection;
  if (state.revision < listed) {
    selection.clearIfDropped();
    follow('outside');
  }
  const toolbar = {
    tools: TOOLS,
    tool,
    disabled: !chosen,
    refusalOf: (name: Tool) =>
      hasManyTiles && ONE_TILE_TOOLS.includes(name) ? 'Choose one tile to use this' : undefined,
    canUndo: !!area?.floating || isDrawing || state.canUndo,
    canRedo: !area?.floating && state.canRedo,
    onSelect: selection.selectTool,
    onStep: change,
  };
  useLayoutEffect(() => {
    try {
      paint(canvas.current, pixels(), 0, 0, size.width);
    } catch (error) {
      onError(messageOf(error));
    }
  }, [pixels, size, canvas, onError]);

  function openDialog(open: () => void) {
    selection.prepare(() => {
      onError('');
      open();
    });
  }
  function choose(next: ChosenTiles) {
    selection.prepare(() => {
      setChosen(next);
      if (next.from.x === next.to.x && next.from.y === next.to.y) return;
      setTool('pencil');
      selection.clear();
    });
  }
  function keyDown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      if (!event.repeat) cancel();
    } else if (!selection.pressKey(event)) pressToolKey(event, toolbar);
  }
  function refresh() {
    const [x, y, width, height] = editor.takeDirty(map);
    if (!width) return;
    paint(
      canvas.current,
      editor.mapRgba(map, x, y, width, height),
      x * tile.width,
      y * tile.height,
      width * tile.width,
    );
  }
  function commit() {
    try {
      editor.commit();
    } finally {
      selection.clear();
      changed();
    }
  }
  function changed() {
    setState(itemSnapshot(editor, map));
    refresh();
    onError('');
  }
  function apply(action: Step | LayerAction, targetLayer = layer, layerName = '') {
    if (action === 'undo' || action === 'redo') {
      editor[action]();
      selection.clear();
    } else changeLayer(editor, map, action, targetLayer, layerName);
    follow(action);
    refresh();
    onError('');
  }
  function follow(action: Step | LayerAction | 'outside') {
    const next = itemSnapshot(editor, map);
    setLayer(layerAfter(action, layer, layers, next.layers));
    setState(next);
  }
  function change(action: Step | LayerAction, targetLayer?: number) {
    if (selection.absorbs(action)) return;
    selection.prepare(() => {
      try {
        apply(action, targetLayer);
      } catch (error) {
        onError(action === 'add' ? additionIssue('layer', layers.length, error) : messageOf(error));
      }
    });
  }
  function pointer(event: PointerEvent<HTMLElement>, point: Point) {
    const at = selection.pointOf(event, point);
    if (!block || !at) return;
    if (tool === 'select') return selection.select(event, point, at);
    if (tool === 'picker') return pick(at);
    draw(event, at, tool === 'fill', () => {
      const { x, y, width, height } = block;
      editor.beginOnMap(map, layer, tool, [at.x, at.y], chosen.image.id, [x, y, width, height]);
    });
  }
  function pick({ x, y }: Point) {
    const [position, column, row] = editor.pickTile(map, x, y);
    const image = images.find(({ id }) => id === editor.images()[position]);
    const picked = { x: column, y: row };
    if (image) setChosen({ image, from: picked, to: picked });
    onError('');
  }

  const { width, height } = tool === 'pencil' && block ? block : { width: 1, height: 1 };
  return (
    <PanelLayout onClickCapture={surface.focusAfterClick}>
      <Tools {...toolbar}>
        {(area || copySize) && <SelectionTools actions={CELL_ACTIONS} stateOf={selection.stateOf} />}
      </Tools>
      <ViewportStatus {...surface} positionLabel="Cell" hint={selection.hint} />
      <Viewport {...surface}>
        {hovered && chosen && tool !== 'select' && (
          <AreaFrame
            {...surface}
            label="Cells to change"
            className="chosen-tiles"
            area={{ ...hovered, width, height }}
          />
        )}
        {area && <AreaFrame {...surface} label="Selection" area={area} />}
      </Viewport>
      <SidePanel
        {...panels.side}
        disabled={isDrawing}
        top={
          block && (
            <fieldset>
              <legend>Tiles to place</legend>
              <div className="tile">
                <PictureCanvas
                  key={[chosen.image.id, listed, block.x, block.y, block.width, block.height].join()}
                  label="Chosen tiles"
                  width={block.width * tile.width}
                  height={block.height * tile.height}
                  box={CHOSEN_PICTURE}
                  pixels={() =>
                    editor.rgba(
                      chosen.image.id,
                      0,
                      block.x * tile.width,
                      block.y * tile.height,
                      block.width * tile.width,
                      block.height * tile.height,
                    )
                  }
                  onError={onError}
                />
                <div>
                  <Link
                    to={pathOf(chosen.image)}
                    title={`Edit image ${chosen.image.name}`}
                    className="block truncate font-semibold underline"
                  >
                    {chosen.image.name}
                  </Link>
                  <small role="status">
                    {hasManyTiles ? `${block.width} × ${block.height} tiles` : counted(1, 'tile')}
                    <span className="unseen">{`, column ${block.x + 1}, row ${block.y + 1}`}</span>
                  </small>
                </div>
              </div>
            </fieldset>
          )
        }
      >
        <Layers
          layers={layers}
          layer={layer}
          legend="Layers"
          disabled={isDrawing}
          onOpen={openDialog}
          onSelect={(next) => selection.prepare(() => setLayer(next))}
          onChange={change}
          onEdit={apply}
          onError={onError}
        />
      </SidePanel>
      <BottomPanel name="Tiles" {...panels.bottom} disabled={isDrawing}>
        {chosen ? (
          <ViewportSelect
            aria-label="Tiles"
            className={`${PANEL_SELECT} closed:hidden`}
            value={chosen.image.id}
            onChoose={(id) => {
              const image = images.find((entry) => entry.id === id);
              if (image) choose({ image, ...FIRST_TILE });
            }}
            focusViewport={surface.focus}
          >
            {images.map(({ id, name }) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </ViewportSelect>
        ) : (
          <p className="closed:hidden">{`No image is cut into ${tile.width} × ${tile.height} px tiles.`}</p>
        )}
        <div className="ml-auto">
          <Menu
            label="Tiles menu"
            disabled={isDrawing}
            groups={[[{ label: 'Export map…', onChoose: () => openDialog(() => setExporting(true)) }]]}
          />
        </div>
        {isExporting && <MapExportDialog editor={editor} item={item} state={state} close={() => setExporting(false)} />}
        {chosen && (
          <TileSheet
            editor={editor}
            chosen={chosen}
            tile={tile}
            isSideOpen={panels.side.isOpen}
            ignoresArrowKeys={!!area?.floating}
            onChoose={choose}
            onError={onError}
          />
        )}
      </BottomPanel>
    </PanelLayout>
  );
}

function layoutOf(editor: WasmEditor, map: string) {
  const [columns, rows, width, height] = editor.mapSize(map);
  return { columns, rows, tile: { width, height }, size: { width: columns * width, height: rows * height } };
}

function hasTilesOf(editor: WasmEditor, image: string, { width, height }: Size) {
  const [, tileWidth, tileHeight] = editor.tiles(image);
  return tileWidth === width && tileHeight === height;
}
