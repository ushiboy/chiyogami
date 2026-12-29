import type { ReactNode } from 'react';
import { tv } from 'tailwind-variants/lite';

const column = tv({
  base: 'col-start-2 row-start-2 -row-end-1 flex flex-col gap-2 overflow-auto p-1.5',
  variants: { isDimmed: { true: 'opacity-53' } },
});

interface Props {
  top: ReactNode;
  isDimmed?: boolean;
  children: ReactNode;
}
export function SideColumn({ top, isDimmed, children }: Props) {
  return (
    <aside className={column({ isDimmed })}>
      {top && (
        <div className="flex max-h-[max(50%,--spacing(32))] shrink-0 flex-col border-b border-line pb-2">{top}</div>
      )}
      <div className="flex min-h-44 flex-1 flex-col gap-1.5">{children}</div>
    </aside>
  );
}
