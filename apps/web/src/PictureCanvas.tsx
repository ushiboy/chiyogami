import { useEffectEvent, useLayoutEffect, useRef } from 'react';

import { paint } from './editor/core';
import { fittedSize, type Size } from './editor/viewport';
import { messageOf } from './messageOf';

const LARGEST = { width: 320, height: 160 };

interface Props extends Size {
  label: string;
  box?: Size;
  pixels: () => Uint8Array;
  onError: (message: string) => void;
}
export function PictureCanvas({ label, width, height, box = LARGEST, pixels, onError }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const draw = useEffectEvent(() => {
    try {
      paint(canvas.current, pixels(), 0, 0, width);
    } catch (error) {
      onError(messageOf(error));
    }
  });
  useLayoutEffect(() => draw(), []);
  return (
    <canvas ref={canvas} aria-label={label} style={fittedSize({ width, height }, box)} width={width} height={height} />
  );
}
