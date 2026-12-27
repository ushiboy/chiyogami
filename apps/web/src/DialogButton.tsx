import { type ReactNode, useLayoutEffect, useRef, useState } from 'react';

export interface Props {
  title: string;
  label?: string;
  disabled?: boolean;
  onOpen: (open: () => void) => void;
  children: (close: () => void) => ReactNode;
}
export function DialogButton({ title, label = title, disabled, onOpen, children }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [isOpen, setOpen] = useState(false);
  useLayoutEffect(() => {
    const shown = dialog.current;
    if (!isOpen || !shown) return;
    shown.showModal();
    return () => shown.close();
  }, [isOpen]);
  const close = () => setOpen(false);
  return (
    <>
      <button disabled={disabled} onClick={() => onOpen(() => setOpen(true))}>
        {label}…
      </button>
      <dialog
        ref={dialog}
        className="wide"
        aria-label={title}
        onCancel={(event) => {
          event.preventDefault();
          close();
        }}
      >
        {isOpen && children(close)}
      </dialog>
    </>
  );
}
