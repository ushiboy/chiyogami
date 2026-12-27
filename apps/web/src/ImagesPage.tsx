import { useLayoutEffect, useRef } from 'react';

import type { ImageSummary } from './editor/core';
import { Files, projectName, type Props as FilesProps } from './Files';
import { AddImage, CARD_PICTURE, DeleteImage, RenameImage } from './ImageDialogs';
import { counted, ImageList } from './ImageList';

interface Props extends Omit<FilesProps, 'actions'> {
  images: ImageSummary[];
  onAdd: (id: string) => void;
}
export function ImagesPage({ images, onAdd, ...files }: Props) {
  const { editor, save, onError } = files;
  const name = projectName(editor);
  const page = useRef<HTMLDivElement>(null);
  const deleted = useRef<{ id: string; index: number } | undefined>(undefined);
  useLayoutEffect(() => {
    if (!deleted.current || images.some(({ id }) => id === deleted.current?.id)) return;
    const links = page.current?.querySelectorAll('a');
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
    <div ref={page} className="images-page">
      <div className="bar">
        <h2 title={name}>{name}</h2>
        <span>{counted(images.length, 'image')}</span>
        <Files actions={['PNG']} {...files} />
        <AddImage editor={editor} images={images} save={save} onError={onError} onAdd={onAdd} />
      </div>
      <ImageList className="cards" editor={editor} images={images} picture={CARD_PICTURE} onError={onError}>
        {(image, index) => (
          <div role="group" aria-label={image.name}>
            <RenameImage image={image} save={save} onError={onError} />
            <DeleteImage
              editor={editor}
              image={image}
              onError={onError}
              onDelete={() => deleteImage(image.id, index)}
            />
          </div>
        )}
      </ImageList>
    </div>
  );
}
