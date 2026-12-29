import type { MouseEventHandler, ReactNode } from 'react';
import { tv } from 'tailwind-variants/lite';

const layout = tv({
  base: 'grid min-h-0 grid-cols-[minmax(0,1fr)_auto] grid-rows-[auto_minmax(0,1fr)_auto_auto]',
  variants: { isPlaying: { true: 'playing' } },
});
const side = tv({
  base: 'col-start-2 row-start-2 -row-end-1 box-border flex w-(--side-width) flex-col gap-2 overflow-auto border-l border-line bg-white px-(--workspace-gap) pt-2 pb-3',
  variants: { isDimmed: { true: '*:opacity-53' } },
});

interface LayoutProps {
  isPlaying?: boolean;
  onClickCapture: MouseEventHandler;
  children: ReactNode;
}
export function PanelLayout({ isPlaying, onClickCapture, children }: LayoutProps) {
  return (
    <div className={layout({ isPlaying })} onClickCapture={onClickCapture}>
      {children}
    </div>
  );
}

interface SideProps {
  top: ReactNode;
  isDimmed?: boolean;
  children: ReactNode;
}
export function SidePanel({ top, isDimmed, children }: SideProps) {
  return (
    <aside className={side({ isDimmed })}>
      {top && (
        <div className="flex max-h-[max(50%,--spacing(32))] shrink-0 flex-col border-b border-line pb-2">{top}</div>
      )}
      <div className="flex min-h-44 flex-1 flex-col gap-1.5">{children}</div>
    </aside>
  );
}

interface BottomProps {
  name: string;
  children: ReactNode;
}
export function BottomPanel({ name, children }: BottomProps) {
  return (
    <section
      aria-label={name}
      className="frames flex flex-wrap items-center gap-2 border-t border-line bg-white px-(--workspace-gap) py-2.5 text-small"
    >
      <strong>{name}</strong>
      {children}
    </section>
  );
}
