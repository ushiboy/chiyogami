import { useCallback, useLayoutEffect, useRef } from 'react';
import { generatePath, Link } from 'react-router';

import type { ImageSummary } from './editor/core';
import { fittedSize } from './editor/viewport';
import { Files, projectName, type Props as FilesProps } from './Files';
import { AddImage, CARD_PICTURE, counted, DeleteImage, factsOf, RenameImage } from './ImageDialogs';
import { useVisiblePictures } from './useVisiblePictures';

export const IMAGE_ROUTE = '/images/:id';

interface Props extends Omit<FilesProps, 'actions'> {
  images: ImageSummary[];
  onAdd: (id: string) => void;
}
export function ImagesPage({ images, onAdd, ...files }: Props) {
  const { editor, save, onError } = files;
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
  const deleted = useRef<{ id: string; index: number } | undefined>(undefined);
  useLayoutEffect(() => {
    if (!deleted.current || images.some(({ id }) => id === deleted.current?.id)) return;
    const links = cards.current?.querySelectorAll('a');
    links?.item(Math.min(deleted.current.index, links.length - 1)).focus();
    deleted.current = undefined;
  }, [images]);
  async function deleteImage(id: string, index: number) {
    deleted.current = { id, index };
    try {
      await save.change((project) => project.deleteImage(id));
    } catch (error) {
      deleted.current = undefined;
      throw error;
    }
  }
  return (
    <div className="images-page">
      <div className="bar">
        <h2 title={name}>{name}</h2>
        <span>{counted(images.length, 'image')}</span>
        <Files actions={['PNG']} {...files} />
        <AddImage editor={editor} images={images} save={save} onError={onError} onAdd={onAdd} />
      </div>
      <ul ref={cards} className="cards">
        {images.map((image, index) => {
          const dialog = { image, onError };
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
                <RenameImage {...dialog} save={save} />
                <DeleteImage {...dialog} editor={editor} onDelete={() => deleteImage(image.id, index)} />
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
