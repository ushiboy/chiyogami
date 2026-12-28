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
  const dialog = useRef<HTMLDialogElement>(null);
  const [isOpen, setOpen] = useState(false);
  useLayoutEffect(() => {
    const shown = dialog.current;
    if (!isOpen || !shown) return;
    shown.showModal();
    return () => shown.close();
  }, [isOpen]);
  const close = () => setOpen(false);
  const opener = { disabled, onClick: () => onOpen(() => setOpen(true)) };
  return (
    <>
      {icon ? (
        <IconButton {...opener} label={`${label}…`} icon={icon} size={size} />
      ) : (
        <button {...opener}>{label}…</button>
      )}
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
