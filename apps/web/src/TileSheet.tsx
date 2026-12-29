import { type KeyboardEvent, type PointerEvent, useCallback, useLayoutEffect, useRef } from 'react';

import type { Item, WasmEditor } from './editor/core';
import { areaBetween, ARROWS, clampTo, imageCoordinate, type Point, type Size } from './editor/viewport';
import { KEEPS_SCROLL_WHEN_CLOSED } from './Panels';
import { reveal } from './reveal';
import { TilePicture } from './TilePicture';

const TILE_SHOWN_PX = 32;

export interface ChosenTiles {
  image: Item;
  from: Point;
  to: Point;
}

interface Props {
  editor: WasmEditor;
  chosen: ChosenTiles;
  tile: Size;
  isSideOpen: boolean;
  onChoose: (chosen: ChosenTiles) => void;
  onError: (message: string) => void;
}
export function TileSheet({ editor, chosen, tile, isSideOpen, onChoose, onError }: Props) {
  const { image, from, to } = chosen;
  const marker = useRef<HTMLSpanElement>(null);
  const attachMarker = useCallback((node: HTMLSpanElement | null) => {
    marker.current = node;
    revealInSheet(node);
  }, []);
  useLayoutEffect(() => {
    if (isSideOpen) revealInSheet(marker.current);
  }, [isSideOpen]);
  const [columns, rows] = editor.tileGrid(image.id, tile.width, tile.height);
  const grid = { width: columns, height: rows };
  const scale = Math.max(1, Math.floor(TILE_SHOWN_PX / Math.max(tile.width, tile.height)));
  const [width, height] = [tile.width * scale, tile.height * scale];
  const area = areaBetween(from, to);
  function point(event: PointerEvent<HTMLElement>) {
    const isPress = event.type === 'pointerdown';
    if (isPress ? event.button !== 0 : !event.currentTarget.hasPointerCapture(event.pointerId)) return;
    if (isPress) event.currentTarget.setPointerCapture(event.pointerId);
    const box = event.currentTarget.getBoundingClientRect();
    const at = clampTo(
      grid,
      Math.floor(imageCoordinate(event.clientX, box.left, box.width, image.width / tile.width)),
      Math.floor(imageCoordinate(event.clientY, box.top, box.height, image.height / tile.height)),
    );
    if (isPress || at.x !== to.x || at.y !== to.y) onChoose({ image, from: isPress ? at : from, to: at });
  }
  function press(event: KeyboardEvent) {
    const step = ARROWS.get(event.key);
    if (!step || event.ctrlKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    const at = clampTo(grid, to.x + step[0], to.y + step[1]);
    onChoose({ image, from: event.shiftKey ? from : at, to: at });
  }
  return (
    <div className={`tile-sheet ${KEEPS_SCROLL_WHEN_CLOSED}`}>
      <div
        role="application"
        aria-label={`Tiles of ${image.name}`}
        tabIndex={0}
        onKeyDown={press}
        onPointerDown={point}
        onPointerMove={point}
      >
        <TilePicture
          key={`${image.id},${image.revision}`}
          label={image.name}
          width={image.width}
          height={image.height}
          box={{ width: image.width * scale, height: image.height * scale }}
          pixels={image.pixels}
          tile={tile}
          grid={grid}
          onError={onError}
        />
        <div
          className="chosen-tiles"
          style={{
            left: area.x * width,
            top: area.y * height,
            width: area.width * width,
            height: area.height * height,
          }}
        />
        <span
          key={`${to.x},${to.y}`}
          ref={attachMarker}
          style={{ left: to.x * width, top: to.y * height, width, height }}
        />
      </div>
    </div>
  );
}

function revealInSheet(tile: HTMLElement | null) {
  if (tile) reveal(tile.closest<HTMLElement>('.tile-sheet'), tile);
}
