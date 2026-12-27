import type { ReactNode } from 'react';

import { useModal } from './useModal';

export interface Props {
  title: string;
  label?: string;
  disabled?: boolean;
  onOpen: (open: () => void) => void;
  children: (close: () => void) => ReactNode;
}
export function DialogButton({ title, label = title, disabled, onOpen, children }: Props) {
  const { isOpen, open, close, dialog } = useModal();
  return (
    <>
      <button disabled={disabled} onClick={() => onOpen(open)}>
        {label}…
      </button>
      <dialog {...dialog} className="wide" aria-label={title}>
        {isOpen && children(close)}
      </dialog>
    </>
  );
}
