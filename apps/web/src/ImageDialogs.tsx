import { type FormEvent, type ReactNode, useState } from 'react';

import { DialogButton } from './DialogButton';
import type { Autosave } from './editor/autosave';
import { hexColors, type ImageSummary, type WasmEditor } from './editor/core';
import { Confirmation, ImageFields, imageFields } from './Files';
import { PictureCanvas } from './PictureCanvas';
import { useAttempt } from './useAttempt';

export const CARD_PICTURE = { width: 168, height: 128 };

interface Props {
  editor: WasmEditor;
  image: ImageSummary;
  save: Autosave;
  onError: (message: string) => void;
}
interface AddProps extends Omit<Props, 'image'> {
  images: ImageSummary[];
  onAdd: (id: string) => void;
}
export function AddImage({ editor, images, save, onError, onAdd }: AddProps) {
  const [first] = images;
  async function add(form: FormData) {
    const fields = imageFields(form);
    let added = '';
    await save.change((project) => {
      project.addImage(...fields);
      [added] = project.images().slice(-1);
    });
    onAdd(added);
  }
  return (
    <DialogButton title="Add image" onOpen={clearing(onError)}>
      {(close) => (
        <ImageForm title="Add image" action="Add image" onSubmit={add} close={close} onError={onError}>
          <ImageFields name={`Image ${images.length + 1}`} colors={hexColors(editor, first.id)} />
          <p>Starts with the colors of {first.name}, the first image. Each image keeps its own palette.</p>
        </ImageForm>
      )}
    </DialogButton>
  );
}

export function RenameImage({ image, save, onError }: Omit<Props, 'editor'>) {
  function rename(form: FormData) {
    return save.change((project) => project.renameImage(image.id, String(form.get('name'))));
  }
  return (
    <DialogButton title="Rename image" label="Rename" onOpen={clearing(onError)}>
      {(close) => (
        <ImageForm title="Rename image" action="Rename" onSubmit={rename} close={close} onError={onError}>
          <label>
            Name
            <input autoFocus name="name" defaultValue={image.name} />
          </label>
        </ImageForm>
      )}
    </DialogButton>
  );
}

interface DeleteProps extends Props {
  onDelete: () => Promise<void>;
}
export function DeleteImage({ editor, image, save, onError, onDelete }: DeleteProps) {
  const { id, name, width, height } = image;
  const [issue, setIssue] = useState('');
  const { attempt } = useAttempt(onError);
  function openIfDeletable(open: () => void) {
    void attempt(async () => {
      editor.checkImageDeletion(id);
      await save.checkDeletable(id);
      setIssue('');
      open();
    }, onError);
  }
  return (
    <DialogButton title="Delete image" label="Delete" onOpen={openIfDeletable}>
      {(close) => (
        <Confirmation
          question="Delete image?"
          action="Delete"
          editor={editor}
          onConfirm={() =>
            void attempt(async () => {
              await onDelete();
              close();
            }, setIssue)
          }
          onCancel={close}
        >
          <PictureCanvas
            label="Image preview"
            width={width}
            height={height}
            box={CARD_PICTURE}
            pixels={() => editor.frameRgba(id, 0)}
            onError={setIssue}
          />
          {issue && <p role="alert">{issue}</p>}
          <p className="facts">
            <strong>{name}</strong> · {factsOf(image)}
          </p>
          <p>
            Its layers, frames, ranges and palette go with it. Deleting an image can’t be undone. Save project downloads
            the project as it is now, with this image.
          </p>
        </Confirmation>
      )}
    </DialogButton>
  );
}

export function factsOf({ width, height, frameCount }: ImageSummary) {
  return `${width} × ${height} px · ${counted(frameCount, 'frame')}`;
}

export function counted(count: number, noun: string) {
  return `${count} ${noun}${count === 1 ? '' : 's'}`;
}

interface FormProps {
  title: string;
  action: string;
  onSubmit: (form: FormData) => Promise<void>;
  close: () => void;
  onError: (message: string) => void;
  children: ReactNode;
}
function ImageForm({ title, action, onSubmit, close, onError, children }: FormProps) {
  const [issue, setIssue] = useState('');
  const { attempt } = useAttempt(onError);
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void attempt(async () => {
      await onSubmit(form);
      close();
    }, setIssue);
  }
  return (
    <form onSubmit={submit}>
      <h2>{title}</h2>
      {children}
      {issue && <p role="alert">{issue}</p>}
      <div className="dialog-actions">
        <button type="button" onClick={close}>
          Cancel
        </button>
        <button>{action}</button>
      </div>
    </form>
  );
}

function clearing(onError: (message: string) => void) {
  return (open: () => void) => {
    onError('');
    open();
  };
}
