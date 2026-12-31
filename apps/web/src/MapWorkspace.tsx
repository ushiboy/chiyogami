import { type PointerEvent, useLayoutEffect, useState } from 'react';
import { Link } from 'react-router';

import { counted, type Asset, itemSnapshot, paint, type WasmEditor } from './editor/core';
import { areaBetween, clampTo, type Point, type Size } from './editor/viewport';
import { clearing } from './ItemDialogs';
import { pathOf } from './ItemList';
import { changeLayer, type LayerAction, layerAfter, Layers } from './Layers';
import { MapExportDialog } from './MapExportDialog';
import { Menu } from './Menu';
import { additionIssue, messageOf } from './messageOf';
import { BottomPanel, PANEL_SELECT, PanelLayout, type Panels, SidePanel } from './Panels';
import { PictureCanvas } from './PictureCanvas';
import { TileSheet, type ChosenTiles } from './TileSheet';
import { DRAWING_TOOLS, pickerTool, pressToolKey, type Step, Tools } from './Tools';
import { useStroke } from './useStroke';
import { useViewport, Viewport, ViewportSelect, ViewportStatus } from './Viewport';

const TOOLS = [...DRAWING_TOOLS, [pickerTool('Tile picker')]] as const;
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
  const area = chosen && areaBetween(chosen.from, chosen.to);
  const hasManyTiles = !!area && area.width * area.height > 1;
  const [tool, setTool] = useState<Tool>('pencil');
  const [hovered, setHovered] = useState<Point>();
  const [state, setState] = useState(() => itemSnapshot(editor, map));
  useLayoutEffect(() => onRevision(state.revision, map), [onRevision, state.revision, map]);
  const [layer, setLayer] = useState(0);
  const { layers } = state;
  if (state.revision < listed) follow('outside');
  const surface = useViewport<'draw'>(size, {
    cell: tile,
    onPointer: pointer,
    onHover: setHovered,
    onInterrupt: () => drop(),
    onKeyDown: keyDown,
  });
  const { zoom, placement, canvas, active } = surface;
  const { isDrawing, drop, draw } = useStroke(surface, { editor, refresh, commit, onError });
  const toolbar = {
    tools: TOOLS,
    tool,
    disabled: !chosen,
    refusalOf: (name: Tool) =>
      hasManyTiles && ONE_TILE_TOOLS.includes(name) ? 'Choose one tile to use this' : undefined,
    canUndo: isDrawing || state.canUndo,
    canRedo: state.canRedo,
    onSelect: selectTool,
    onStep: change,
  };
  useLayoutEffect(() => {
    try {
      paint(canvas.current, pixels(), 0, 0, size.width);
    } catch (error) {
      onError(messageOf(error));
    }
  }, [pixels, size, canvas, onError]);

  function selectTool(name: Tool) {
    if (!active.current) setTool(name);
  }
  function choose(next: ChosenTiles) {
    setChosen(next);
    if (next.from.x !== next.to.x || next.from.y !== next.to.y) setTool('pencil');
  }
  function keyDown(event: KeyboardEvent) {
    if (event.key === 'Escape') drop();
    else pressToolKey(event, toolbar);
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
    editor.commit();
    setState(itemSnapshot(editor, map));
    refresh();
    onError('');
  }
  function apply(action: Step | LayerAction, targetLayer = layer, layerName = '') {
    if (action === 'undo' || action === 'redo') editor[action]();
    else changeLayer(editor, map, action, targetLayer, layerName);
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
    if (active.current) {
      if (action === 'undo' || action === 'redo') drop();
      return;
    }
    try {
      apply(action, targetLayer);
    } catch (error) {
      onError(action === 'add' ? additionIssue('layer', layers.length, error) : messageOf(error));
    }
  }
  function pointer(event: PointerEvent<HTMLElement>, point: Point) {
    const stroke = active.current;
    if (!area || (!stroke && (event.target !== canvas.current || event.button !== 0))) return;
    const at = stroke ? point : clampTo({ width: columns, height: rows }, point.x, point.y);
    if (tool === 'picker') return pick(at);
    draw(event, at, tool === 'fill', () => {
      const { x, y, width, height } = area;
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

  const changed = tool === 'pencil' && area ? area : { width: 1, height: 1 };
  return (
    <PanelLayout onClickCapture={surface.focusAfterClick}>
      <Tools {...toolbar} />
      <ViewportStatus {...surface} positionLabel="Cell" />
      <Viewport {...surface}>
        {hovered && chosen && (
          <div className="selection-plane" style={placement}>
            <div
              aria-label="Cells to change"
              className="chosen-tiles"
              style={{
                left: hovered.x * tile.width * zoom,
                top: hovered.y * tile.height * zoom,
                width: changed.width * tile.width * zoom,
                height: changed.height * tile.height * zoom,
              }}
            />
          </div>
        )}
      </Viewport>
      <SidePanel
        {...panels.side}
        disabled={isDrawing}
        top={
          area && (
            <fieldset>
              <legend>Tiles to place</legend>
              <div className="tile">
                <PictureCanvas
                  key={[chosen.image.id, listed, area.x, area.y, area.width, area.height].join()}
                  label="Chosen tiles"
                  width={area.width * tile.width}
                  height={area.height * tile.height}
                  box={CHOSEN_PICTURE}
                  pixels={() =>
                    editor.rgba(
                      chosen.image.id,
                      0,
                      area.x * tile.width,
                      area.y * tile.height,
                      area.width * tile.width,
                      area.height * tile.height,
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
                    {hasManyTiles ? `${area.width} × ${area.height} tiles` : counted(1, 'tile')}
                    <span className="unseen">{`, column ${area.x + 1}, row ${area.y + 1}`}</span>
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
          onOpen={clearing(onError)}
          onSelect={setLayer}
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
              if (image) setChosen({ image, ...FIRST_TILE });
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
            groups={[[{ label: 'Export map…', onChoose: () => clearing(onError)(() => setExporting(true)) }]]}
          />
        </div>
        {isExporting && <MapExportDialog editor={editor} item={item} state={state} close={() => setExporting(false)} />}
        {chosen && (
          <TileSheet
            editor={editor}
            chosen={chosen}
            tile={tile}
            isSideOpen={panels.side.isOpen}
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
