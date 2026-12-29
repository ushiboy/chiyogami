import { type ReactNode, useLayoutEffect, useRef, useState } from 'react';

import { IconButton, type Props as IconButtonProps } from './IconButton';

export interface Props extends Partial<Pick<IconButtonProps, 'icon' | 'size'>> {
  title: string;
  label?: string;
  disabled?: boolean;
  onOpen: (open: () => void) => void;
  children: (close: () => void) => ReactNode;
}
export function DialogButton({ title, label = title, icon, size, disabled, onOpen, children }: Props) {
  const [isOpen, setOpen] = useState(false);
  const close = () => setOpen(false);
  const opener = { disabled, onClick: () => onOpen(() => setOpen(true)) };
  return (
    <>
      {icon ? (
        <IconButton {...opener} label={`${label}…`} icon={icon} size={size} />
      ) : (
        <button {...opener}>{label}…</button>
      )}
      {isOpen && (
        <Dialog title={title} close={close}>
          {children(close)}
        </Dialog>
      )}
    </>
  );
}

interface DialogProps {
  title: string;
  close: () => void;
  children: ReactNode;
}
export function Dialog({ title, close, children }: DialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const shown = dialog.current;
    shown?.showModal();
    return () => shown?.close();
  }, []);
  return (
    <dialog
      ref={dialog}
      className="wide"
      aria-label={title}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
    >
      {children}
    </dialog>
  );
}
