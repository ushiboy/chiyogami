import { type SyntheticEvent, useLayoutEffect, useRef, useState } from 'react';

/** Shows the `<dialog>` that gets the answered `dialog` props as modal while `isOpen`. */
export function useModal() {
  const ref = useRef<HTMLDialogElement>(null);
  const [isOpen, setOpen] = useState(false);
  useLayoutEffect(() => {
    const shown = ref.current;
    if (!isOpen || !shown) return;
    shown.showModal();
    return () => shown.close();
  }, [isOpen]);
  const close = () => setOpen(false);
  function onCancel(event: SyntheticEvent) {
    event.preventDefault();
    close();
  }
  return { isOpen, open: () => setOpen(true), close, dialog: { ref, onCancel } };
}
