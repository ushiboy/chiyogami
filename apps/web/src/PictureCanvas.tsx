import { useEffectEvent, useLayoutEffect, useRef } from 'react';

import { paint } from './editor/core';
import { messageOf } from './messageOf';

const LARGEST_WIDTH_PX = 320;
const LARGEST_HEIGHT_PX = 160;

interface Props {
  label?: string;
  width: number;
  height: number;
  scale?: number;
  pixels: () => Uint8Array;
  onError: (message: string) => void;
}
export function PictureCanvas({
  label,
  width,
  height,
  scale = Math.min(LARGEST_WIDTH_PX / width, LARGEST_HEIGHT_PX / height),
  pixels,
  onError,
}: Props) {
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
    <canvas
      ref={canvas}
      aria-label={label}
      aria-hidden={!label}
      style={{ width: Math.max(1, width * scale), height: Math.max(1, height * scale) }}
      width={width}
      height={height}
    />
  );
}
