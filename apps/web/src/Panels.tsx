import { type MouseEventHandler, type ReactNode, useState } from 'react';
import { LuPanelBottomClose, LuPanelBottomOpen, LuPanelRightClose, LuPanelRightOpen } from 'react-icons/lu';
import { tv } from 'tailwind-variants/lite';

import { IconButton } from './IconButton';

export const KEEPS_SCROLL_WHEN_CLOSED =
  'closed:invisible closed:absolute closed:inset-x-(--workspace-gap) closed:top-full';

const layout = tv({
  base: 'grid min-h-0 grid-cols-[minmax(0,1fr)_auto] grid-rows-[auto_minmax(0,1fr)_auto_auto]',
  variants: { isPlaying: { true: 'playing' } },
});
const sideContent = tv({
  base: 'box-border flex h-full w-(--side-width) flex-col gap-2 overflow-auto px-(--workspace-gap) pt-2 pb-3 closed:invisible',
  variants: { isDimmed: { true: 'opacity-53' } },
});

export type Panels = ReturnType<typeof usePanels>;

interface Folding {
  isOpen: boolean;
  onToggle: () => void;
  disabled: boolean;
}

export function usePanels() {
  const [isSideOpen, setSideOpen] = useState(true);
  const [isBottomOpen, setBottomOpen] = useState(true);
  return {
    side: { isOpen: isSideOpen, onToggle: () => setSideOpen(!isSideOpen) },
    bottom: { isOpen: isBottomOpen, onToggle: () => setBottomOpen(!isBottomOpen) },
  };
}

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

interface SideProps extends Folding {
  top: ReactNode;
  isDimmed?: boolean;
  children: ReactNode;
}
export function SidePanel({ top, isDimmed, children, ...folding }: SideProps) {
  return (
    <aside
      data-closed={!folding.isOpen || undefined}
      className="relative col-start-2 row-start-2 -row-end-1 overflow-clip border-l border-line bg-white data-closed:w-11"
    >
      <div className="absolute top-1.5 right-1.5 z-1">
        <Toggle name="side panel" icons={[LuPanelRightClose, LuPanelRightOpen]} {...folding} />
      </div>
      <div className={sideContent({ isDimmed })}>
        {top && (
          <div className="flex max-h-[max(50%,--spacing(32))] shrink-0 flex-col border-b border-line pb-2">{top}</div>
        )}
        <div className="flex min-h-44 flex-1 flex-col gap-1.5">{children}</div>
      </div>
    </aside>
  );
}

interface BottomProps extends Folding {
  name: string;
  children: ReactNode;
}
export function BottomPanel({ name, children, ...folding }: BottomProps) {
  return (
    <section
      aria-label={name}
      data-closed={!folding.isOpen || undefined}
      className="frames relative flex flex-wrap items-center gap-2 overflow-clip border-t border-line bg-white px-(--workspace-gap) py-2.5 text-small"
    >
      <strong>{name}</strong>
      <Toggle name={name.toLowerCase()} icons={[LuPanelBottomClose, LuPanelBottomOpen]} {...folding} />
      {children}
    </section>
  );
}

interface ToggleProps extends Folding {
  name: string;
  icons: [hide: typeof LuPanelRightClose, show: typeof LuPanelRightOpen];
}
function Toggle({ name, icons: [hide, show], isOpen, onToggle, disabled }: ToggleProps) {
  return (
    <IconButton
      label={`${isOpen ? 'Hide' : 'Show'} ${name}`}
      icon={isOpen ? hide : show}
      isExpanded={isOpen}
      disabled={disabled}
      onClick={onToggle}
    />
  );
}
