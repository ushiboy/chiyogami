import { type FormEvent, type ReactNode, useState } from 'react';

import { DialogButton } from './DialogButton';
import { hexColors, type ImageSummary, type WasmEditor } from './editor/core';
import { Confirmation, ImageFields, imageFields } from './Files';
import { messageOf } from './messageOf';
import { PictureCanvas } from './PictureCanvas';

export const CARD_PICTURE = { width: 168, height: 128 };

interface Props {
  editor: WasmEditor;
  image: ImageSummary;
  onError: (message: string) => void;
  onChange: () => void;
}
interface AddProps extends Omit<Props, 'image' | 'onChange'> {
  images: ImageSummary[];
  onAdd: (id: string) => void;
}
export function AddImage({ editor, images, onError, onAdd }: AddProps) {
  const [first] = images;
  function add(form: FormData) {
    editor.addImage(...imageFields(form));
    const [added] = editor.images().slice(-1);
    onAdd(added);
  }
  return (
    <DialogButton title="Add image" onOpen={(open) => attempt(open, onError)}>
      {(close) => (
        <ImageForm title="Add image" action="Add image" onSubmit={add} close={close}>
          <ImageFields name={`Image ${images.length + 1}`} colors={hexColors(editor, first.id)} />
          <p>Starts with the colors of {first.name}, the first image. Each image keeps its own palette.</p>
        </ImageForm>
      )}
    </DialogButton>
  );
}

export function RenameImage({ editor, image, onError, onChange }: Props) {
  function rename(form: FormData) {
    editor.renameImage(image.id, String(form.get('name')));
    onChange();
  }
  return (
    <DialogButton title="Rename image" label="Rename" onOpen={(open) => attempt(open, onError)}>
      {(close) => (
        <ImageForm title="Rename image" action="Rename" onSubmit={rename} close={close}>
          <label>
            Name
            <input autoFocus name="name" defaultValue={image.name} />
          </label>
        </ImageForm>
      )}
    </DialogButton>
  );
}

export function DeleteImage({ editor, image, onError, onChange }: Props) {
  const { id, name, width, height } = image;
  const [issue, setIssue] = useState('');
  function openIfDeletable(open: () => void) {
    attempt(() => {
      editor.checkImageDeletion(id);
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
          onConfirm={() => {
            editor.deleteImage(id);
            close();
            onChange();
          }}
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
  onSubmit: (form: FormData) => void;
  close: () => void;
  children: ReactNode;
}
function ImageForm({ title, action, onSubmit, close, children }: FormProps) {
  const [issue, setIssue] = useState('');
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    attempt(() => {
      onSubmit(form);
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

function attempt(action: () => void, onError: (message: string) => void) {
  onError('');
  try {
    action();
  } catch (error) {
    onError(messageOf(error));
  }
}
