import { useCallback, useRef } from 'react';
import { generatePath, Link } from 'react-router';

import type { ImageSummary } from './editor/core';
import { fittedSize } from './editor/viewport';
import { Files, projectName, type Props as FilesProps } from './Files';
import { AddImage, CARD_PICTURE, counted, DeleteImage, factsOf, RenameImage } from './ImageDialogs';
import { useVisiblePictures } from './useVisiblePictures';

export const IMAGE_ROUTE = '/images/:id';

interface Props extends Omit<FilesProps, 'actions'> {
  images: ImageSummary[];
  onChange: () => void;
  onAdd: (id: string) => void;
}
export function ImagesPage({ images, onChange, onAdd, ...files }: Props) {
  const { editor, onError } = files;
  const name = projectName(editor);
  const cards = useRef<HTMLUListElement>(null);
  const pictureOf = useCallback(
    (id: string) => ({
      width: 0,
      height: 0,
      ...images.find((image) => image.id === id),
      pixels: editor.frameRgba(id, 0),
    }),
    [editor, images],
  );
  useVisiblePictures(cards, pictureOf, onError);
  return (
    <div className="images-page">
      <div className="bar">
        <h2 title={name}>{name}</h2>
        <span>{counted(images.length, 'image')}</span>
        <Files actions={['PNG']} {...files} />
        <AddImage
          editor={editor}
          images={images}
          onError={onError}
          onAdd={(id) => {
            onChange();
            onAdd(id);
          }}
        />
      </div>
      <ul ref={cards} className="cards">
        {images.map((image) => {
          const dialog = { editor, image, onError, onChange };
          return (
            <li key={image.id}>
              <Link to={imagePath(image.id)}>
                <span className="thumbnail">
                  <canvas
                    aria-hidden="true"
                    data-picture={image.id}
                    style={fittedSize(image, CARD_PICTURE)}
                    width={0}
                    height={0}
                  />
                </span>
                <strong title={image.name}>{image.name}</strong>
                <small>{factsOf(image)}</small>
              </Link>
              <div role="group" aria-label={image.name}>
                <RenameImage {...dialog} />
                <DeleteImage {...dialog} />
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

export function imagePath(id: string) {
  return generatePath(IMAGE_ROUTE, { id });
}
