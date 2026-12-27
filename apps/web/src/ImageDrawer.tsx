import type { MouseEvent } from 'react';
import { Link } from 'react-router';

import { listImages, type WasmEditor } from './editor/core';
import { projectName } from './Files';
import { counted, ImageList } from './ImageList';
import { useModal } from './useModal';

const PICTURE = { width: 48, height: 48 };

interface Props {
  editor: WasmEditor;
  onError: (message: string) => void;
}
export function ImageDrawer(props: Props) {
  const { isOpen, open, close, dialog } = useModal();
  function closeUnlessInside({ target, currentTarget }: MouseEvent) {
    if (target === currentTarget || (target instanceof Element && target.closest('a'))) close();
  }
  return (
    <>
      <button aria-label="Images" title="Images" aria-haspopup="dialog" aria-expanded={isOpen} onClick={open}>
        ☰
      </button>
      <dialog {...dialog} className="drawer" aria-label="Images" onClick={closeUnlessInside}>
        {isOpen && <Contents {...props} />}
      </dialog>
    </>
  );
}

function Contents({ editor, onError }: Props) {
  const images = listImages(editor);
  return (
    <nav>
      <h2>{projectName(editor)}</h2>
      <small>{counted(images.length, 'image')}</small>
      <ImageList className="rows" editor={editor} images={images} picture={PICTURE} onError={onError} />
      <Link className="button" to="/">
        Manage images
      </Link>
    </nav>
  );
}
