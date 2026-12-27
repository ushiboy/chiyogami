import { type MouseEvent, useId, useLayoutEffect } from 'react';
import { Link } from 'react-router';

import { listImages, type WasmEditor } from './editor/core';
import { projectName } from './Files';
import { counted, ImageList } from './ImageList';

const PICTURE = { width: 48, height: 48 };

interface Props extends ContentsProps {
  isOpen: boolean;
  setOpen: (isOpen: boolean) => void;
}
export function ImageDrawer({ isOpen, setOpen, ...contents }: Props) {
  const id = useId();
  useLayoutEffect(() => () => setOpen(false), [setOpen]);
  return (
    <>
      <button aria-label="Images" title="Images" popoverTarget={id}>
        ☰
      </button>
      <nav
        id={id}
        popover="auto"
        className="drawer"
        aria-label="Images"
        onToggle={({ newState }) => setOpen(newState === 'open')}
        onClick={closeOnLink}
      >
        {isOpen && <Contents {...contents} />}
      </nav>
    </>
  );
}

function closeOnLink({ target, currentTarget }: MouseEvent<HTMLElement>) {
  if (target instanceof Element && target.closest('a')) currentTarget.hidePopover();
}

interface ContentsProps {
  editor: WasmEditor;
  onError: (message: string) => void;
}
function Contents({ editor, onError }: ContentsProps) {
  const images = listImages(editor);
  return (
    <>
      <h2>{projectName(editor)}</h2>
      <small>{counted(images.length, 'image')}</small>
      <ImageList className="rows" editor={editor} images={images} picture={PICTURE} onError={onError} />
      <Link className="button" to="/">
        Manage images
      </Link>
    </>
  );
}
