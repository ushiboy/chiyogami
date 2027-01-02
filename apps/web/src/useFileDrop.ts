import { useEffectEvent, useLayoutEffect, useRef, useState } from 'react';

/** Keeps the browser from opening files dropped anywhere on the page, and hands them to `onDrop` while `canDrop` allows it. Tells whether they would be taken now. */
export function useFileDrop(canDrop: () => boolean, onDrop: (data: DataTransfer) => void) {
  const [isOffered, setOffered] = useState(false);
  const hovered = useRef<EventTarget | null>(null);
  const hover = useEffectEvent((event: DragEvent) => {
    const data = takeFiles(event);
    if (!data) return;
    hovered.current = event.target;
    const isTaken = canDrop();
    data.dropEffect = isTaken ? 'copy' : 'none';
    setOffered(isTaken);
  });
  const drop = useEffectEvent((event: DragEvent) => {
    const data = takeFiles(event);
    if (!data) return;
    setOffered(false);
    if (canDrop()) onDrop(data);
  });
  useLayoutEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    window.addEventListener('dragenter', hover, { signal });
    window.addEventListener('dragover', hover, { signal });
    window.addEventListener(
      'dragleave',
      ({ target }) => {
        if (target === hovered.current) setOffered(false);
      },
      { signal },
    );
    window.addEventListener('drop', drop, { signal });
    return () => controller.abort();
  }, []);
  return isOffered;
}

function takeFiles(event: DragEvent) {
  if (!event.dataTransfer?.types.includes('Files')) return;
  event.preventDefault();
  return event.dataTransfer;
}
