import { type ReactNode, useCallback, useRef } from 'react';
import { generatePath, NavLink } from 'react-router';

import type { ImageSummary, WasmEditor } from './editor/core';
import { fittedSize, type Size } from './editor/viewport';
import { useVisiblePictures } from './useVisiblePictures';

export const IMAGE_ROUTE = '/images/:id';

interface Props {
  editor: WasmEditor;
  images: ImageSummary[];
  className: string;
  picture: Size;
  onError: (message: string) => void;
  children?: (image: ImageSummary, index: number) => ReactNode;
}
export function ImageList({ editor, images, className, picture, onError, children }: Props) {
  const list = useRef<HTMLUListElement>(null);
  const pictureOf = useCallback(
    (id: string) => ({
      width: 0,
      height: 0,
      ...images.find((image) => image.id === id),
      pixels: editor.frameRgba(id, 0),
    }),
    [editor, images],
  );
  useVisiblePictures(list, pictureOf, onError);
  return (
    <ul ref={list} className={className}>
      {images.map((image, index) => (
        <li key={image.id}>
          <NavLink to={imagePath(image.id)}>
            <span className="thumbnail">
              <canvas
                aria-hidden="true"
                data-picture={image.id}
                style={fittedSize(image, picture)}
                width={0}
                height={0}
              />
            </span>
            <strong title={image.name}>{image.name}</strong>
            <small>{factsOf(image)}</small>
          </NavLink>
          {children?.(image, index)}
        </li>
      ))}
    </ul>
  );
}

export function imagePath(id: string) {
  return generatePath(IMAGE_ROUTE, { id });
}

export function factsOf({ width, height, frameCount }: ImageSummary) {
  return `${width} × ${height} px · ${counted(frameCount, 'frame')}`;
}

export function counted(count: number, noun: string) {
  return `${count} ${noun}${count === 1 ? '' : 's'}`;
}
