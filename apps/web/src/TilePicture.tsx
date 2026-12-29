import type { ComponentProps } from 'react';

import type { Size } from './editor/viewport';
import { PictureCanvas } from './PictureCanvas';

interface Props extends ComponentProps<typeof PictureCanvas> {
  tile: Size;
  grid?: Size;
}
export function TilePicture({ tile, grid, ...picture }: Props) {
  return (
    <>
      <PictureCanvas {...picture} />
      {grid && (
        <div
          aria-hidden="true"
          className="pixel-grid"
          style={{
            width: `${(100 * grid.width * tile.width) / picture.width}%`,
            height: `${(100 * grid.height * tile.height) / picture.height}%`,
            backgroundSize: `${100 / grid.width}% ${100 / grid.height}%`,
          }}
        />
      )}
    </>
  );
}
