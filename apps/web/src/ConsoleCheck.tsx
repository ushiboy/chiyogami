import { useMemo } from 'react';

import { counted, type WasmEditor } from './editor/core';
import { type useViewport, ViewportSelect } from './Viewport';

const CONSOLES = [
  ['', 'No check'],
  ['game_boy', 'Game Boy'],
  ['game_boy_color', 'Game Boy Color'],
  ['nes', 'NES / Famicom'],
  ['snes', 'SNES / SFC'],
] as const;
const NOTICE = 'my-1 leading-[1.35]';

type Check = NonNullable<ReturnType<typeof useConsoleCheck>>;

export function useConsoleCheck(
  editor: WasmEditor,
  image: string,
  frame: number,
  revision: bigint,
  chosenConsole: string,
) {
  return useMemo(() => {
    if (!chosenConsole) return;
    const { crowded_tiles: tiles, ...notices } = editor.checkConsole(image, frame, chosenConsole);
    const outline = tiles.map(({ x, y, width, height }) => `M${x} ${y}h${width}v${height}h-${width}z`).join('');
    return { ...notices, revision, tileCount: tiles.length, outline };
  }, [editor, image, frame, revision, chosenConsole]);
}

export function TileMarks({
  outline,
  size,
  placement,
}: Pick<Check, 'outline'> & Pick<ReturnType<typeof useViewport>, 'size' | 'placement'>) {
  return (
    <svg className="tile-marks" aria-hidden="true" viewBox={`0 0 ${size.width} ${size.height}`} style={placement}>
      <path d={outline} />
      <path d={outline} />
    </svg>
  );
}

interface Props {
  chosenConsole: string;
  check: Check | undefined;
  disabled: boolean;
  onChoose: (chosenConsole: string) => void;
  focusViewport: () => void;
}
export function ConsoleCheck({ chosenConsole, check, disabled, onChoose, focusViewport }: Props) {
  return (
    <fieldset className="pt-3" disabled={disabled}>
      <legend className="unseen">Console check</legend>
      <ViewportSelect
        aria-label="Console"
        className="min-w-0 px-1 py-1.5 [font:inherit]"
        value={chosenConsole}
        onChoose={onChoose}
        focusViewport={focusViewport}
      >
        {CONSOLES.map(([name, label]) => (
          <option key={name} value={name}>
            {label}
          </option>
        ))}
      </ViewportSelect>
      {check && <Notices {...check} />}
    </fieldset>
  );
}

export function OutlineMark() {
  return (
    <span
      aria-hidden="true"
      className="inline-block size-[9px] border-2 border-solid border-highlight align-[-1px] outline outline-white"
    />
  );
}

function Notices({ tile_limit, tileCount, image_colors, wrong_colors, more_colors }: Check) {
  if (!tileCount && !image_colors && !wrong_colors.length) return <p className={NOTICE}>Nothing to point out</p>;
  return (
    <>
      {tileCount > 0 && (
        <p className={NOTICE}>
          <OutlineMark />
          {` ${counted(tileCount, 'tile')} ${tileCount === 1 ? 'has' : 'have'} more than ${tile_limit} colors`}
        </p>
      )}
      {image_colors && (
        <p className={NOTICE}>{`${image_colors.used} colors in this frame, ${image_colors.limit} at most`}</p>
      )}
      {wrong_colors.length > 0 && (
        <details>
          <summary className="cursor-pointer">
            {`${counted(wrong_colors.length + more_colors, 'color')} not on this console`}
          </summary>
          <ul className="mt-1.5 mb-0 list-none p-0 leading-[1.7]">
            {wrong_colors.map(({ color, nearest }) => (
              <li key={color}>
                <span className="swatch" role="img" aria-label={color} style={{ background: color }} />
                {' → '}
                <span className="swatch" style={{ background: nearest }} /> <code>{nearest.slice(0, 7)}</code>
              </li>
            ))}
            {more_colors > 0 && <li>{`and ${more_colors} more`}</li>}
          </ul>
        </details>
      )}
    </>
  );
}
