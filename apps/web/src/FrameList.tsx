import { type RefObject, useLayoutEffect } from 'react';
import { tv } from 'tailwind-variants/lite';

import { type Band, bandRows } from './editor/bands';
import type { Size } from './editor/viewport';
import { KEEPS_SCROLL_WHEN_CLOSED } from './Panels';
import { reveal } from './reveal';
import { useVisiblePictures } from './useVisiblePictures';

const BAND_COLORS = ['bg-[#bfded7]', 'bg-[#f4d3ae]', 'bg-[#cbd8f5]', 'bg-[#dfcdea]'];
const thumbnail = tv({
  base: 'sticky bottom-0 z-1 mt-0.5 min-w-14.5 px-px py-1 text-[10px] whitespace-nowrap tabular-nums',
  variants: {
    isPlaying: {
      true: 'shadow-[inset_0_0_0_3px_var(--color-highlight),0_2px_0_4px_white] [-webkit-text-stroke:0.4px]',
      false: 'shadow-[0_2px_0_4px_white]',
    },
    isSelected: { false: '' },
  },
  compoundVariants: [{ isPlaying: true, isSelected: false, class: 'text-[#9b3700]' }],
});
const band = tv({
  base: 'overflow-clip border-0 px-0 py-[3px] text-[12px] font-semibold whitespace-nowrap text-inherit [contain:inline-size] focus-visible:outline-offset-[-3px]',
  variants: { isChosen: { true: 'shadow-[inset_0_0_0_2px_var(--color-accent)]' } },
});

interface Props {
  list: RefObject<HTMLDivElement | null>;
  frames: string[];
  durationsMs: Uint32Array;
  frame: number;
  playingFrame?: number;
  isSideOpen: boolean;
  bands: Band[];
  chosenRange: string;
  disabled: boolean;
  pictureOf: (id: string) => Size & { pixels: Uint8Array };
  onChooseFrame: (position: number) => void;
  onChooseRange: (name: string) => void;
  onError: (message: string) => void;
}
export function FrameList(props: Props) {
  const { list, frames, durationsMs, frame, playingFrame, isSideOpen, bands, chosenRange, disabled } = props;
  const { pictureOf, onChooseFrame, onChooseRange, onError } = props;
  useLayoutEffect(() => reveal(list.current, list.current?.children[frame]), [list, frame]);
  useLayoutEffect(() => {
    if (isSideOpen) reveal(list.current, list.current?.children[frame]);
  }, [list, frame, isSideOpen]);
  useVisiblePictures(list, pictureOf, onError);
  const rows = bandRows(bands);
  const frameRow = Math.max(0, ...rows) + 1;
  return (
    <div
      ref={list}
      className={`grid max-h-45 min-w-0 basis-full auto-cols-max gap-1 overflow-auto p-1.5 ${KEEPS_SCROLL_WHEN_CLOSED}`}
    >
      {frames.map((id, index) => (
        <button
          key={id}
          style={{ gridRow: frameRow }}
          className={thumbnail({ isPlaying: index === playingFrame, isSelected: index === frame })}
          aria-pressed={index === frame}
          aria-label={`Frame ${index + 1}`}
          data-playing={index === playingFrame || undefined}
          title={`${durationsMs[index]} ms`}
          disabled={disabled}
          onClick={() => onChooseFrame(index)}
        >
          <canvas
            aria-hidden="true"
            className="mx-auto mb-1 block size-12 [cursor:inherit] [background-size:12px_12px] object-contain"
            data-picture={id}
            width={0}
            height={0}
          />
          {`${index + 1} · ${durationsMs[index]} ms`}
        </button>
      ))}
      {bands.map(({ name, first, last, label }, index) => (
        <button
          key={name}
          className={band({ isChosen: name === chosenRange, class: BAND_COLORS[index % BAND_COLORS.length] })}
          title={label}
          style={{ gridRow: rows[index], gridColumn: `${first + 1} / ${last + 2}` }}
          aria-pressed={name === chosenRange}
          disabled={disabled}
          onClick={() => onChooseRange(name === chosenRange ? '' : name)}
        >
          <span className="sticky inset-x-1.5 px-1">{label}</span>
        </button>
      ))}
    </div>
  );
}
