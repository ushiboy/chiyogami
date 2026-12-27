import { useState } from 'react';

import { DialogButton } from './DialogButton';
import { counted, type WasmEditor } from './editor/core';
import { clearing, ItemForm, type Props } from './ItemDialogs';
import { messageOf } from './messageOf';
import { PictureCanvas } from './PictureCanvas';

const PICTURE = { width: 416, height: 192 };
const TILE_PX = 16;

export function TilesDialog(props: Props) {
  return (
    <DialogButton title={`Tiles of ${props.item.name}`} label="Tiles" onOpen={clearing(props.onError)}>
      {(close) => <TilesForm {...props} close={close} />}
    </DialogButton>
  );
}

function TilesForm({ editor, item, save, onError, close }: Props & { close: () => void }) {
  const { id, name, width, height, pixels } = item;
  const [first, savedWidth = TILE_PX, savedHeight = TILE_PX] = editor.tiles(id);
  const [isUsed, setUsed] = useState(first !== undefined);
  const [tileWidth, setTileWidth] = useState(String(savedWidth));
  const [tileHeight, setTileHeight] = useState(String(savedHeight));
  const [failure, setFailure] = useState('');
  const size = [Number(tileWidth), Number(tileHeight)] as const;
  const { grid, issue = failure } = isUsed ? cut(editor, id, ...size) : {};
  function saveTiles() {
    return save.change((project) => (isUsed ? project.setTileSize(id, ...size) : project.setTileSize(id)));
  }
  return (
    <ItemForm
      title={`Tiles of ${name}`}
      action="Save tiles"
      disabled={isUsed && !grid}
      onSubmit={saveTiles}
      close={close}
      onError={onError}
    >
      <label className="check">
        <input autoFocus type="checkbox" checked={isUsed} onChange={(event) => setUsed(event.target.checked)} />
        Use this image as tiles
      </label>
      <div className="pair">
        {(
          [
            ['Tile width', tileWidth, setTileWidth],
            ['Tile height', tileHeight, setTileHeight],
          ] as const
        ).map(([label, value, setValue]) => (
          <label key={label}>
            {label}
            <input
              type="number"
              step="any"
              disabled={!isUsed}
              value={value}
              onChange={(event) => setValue(event.target.value)}
            />
          </label>
        ))}
      </div>
      <div className="tiles-preview">
        <div>
          <PictureCanvas
            label="Tiles preview"
            width={width}
            height={height}
            box={PICTURE}
            pixels={pixels}
            onError={setFailure}
          />
          {grid && (
            <div
              aria-hidden="true"
              className="grid"
              style={{
                width: `${(100 * grid.columns * size[0]) / width}%`,
                height: `${(100 * grid.rows * size[1]) / height}%`,
                backgroundSize: `${100 / grid.columns}% ${100 / grid.rows}%`,
              }}
            />
          )}
        </div>
      </div>
      {issue && <p role="alert">{issue}</p>}
      {grid && (
        <>
          <p>
            <strong>
              {counted(grid.columns, 'column')} × {counted(grid.rows, 'row')} ·{' '}
              {counted(grid.columns * grid.rows, 'tile')}
            </strong>
          </p>
          <p>
            {(grid.columns * size[0] < width || grid.rows * size[1] < height) &&
              'Pixels left over at the right and bottom are not used. '}
            These tiles can be placed on maps made of {size[0]} × {size[1]} px tiles.
          </p>
        </>
      )}
    </ItemForm>
  );
}

function cut(editor: WasmEditor, image: string, width: number, height: number) {
  try {
    const [columns, rows] = editor.tileGrid(image, width, height);
    return { grid: { columns, rows } };
  } catch (error) {
    return { issue: messageOf(error) };
  }
}
