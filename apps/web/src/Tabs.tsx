import { Activity, type KeyboardEvent, type ReactNode, useId, useState } from 'react';
import { tv } from 'tailwind-variants/lite';

const tab = tv({
  base: 'grow rounded-none border-0 border-b-2 bg-transparent px-0 py-1.5 text-small focus-visible:-outline-offset-3 narrow:text-[12px]',
  variants: { isShown: { true: 'border-accent', false: 'border-line' } },
});

interface Props {
  label: string;
  tabs: { name: string; mark?: ReactNode; panel: ReactNode }[];
}
export function Tabs({ label, tabs }: Props) {
  const id = useId();
  const [shown, setShown] = useState(0);
  function press(event: KeyboardEvent<HTMLElement>) {
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    const last = tabs.length - 1;
    const next = new Map([
      ['ArrowLeft', shown === 0 ? last : shown - 1],
      ['ArrowRight', shown === last ? 0 : shown + 1],
      ['Home', 0],
      ['End', last],
    ]).get(event.key);
    if (next === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    setShown(next);
    event.currentTarget.querySelectorAll('button')[next].focus();
  }
  return (
    <>
      <div role="tablist" aria-label={label} className="flex shrink-0" onKeyDown={press}>
        {tabs.map(({ name, mark }, index) => (
          <button
            key={name}
            role="tab"
            id={`${id}tab${index}`}
            aria-controls={`${id}panel${index}`}
            aria-selected={index === shown}
            tabIndex={index === shown ? 0 : -1}
            className={tab({ isShown: index === shown })}
            onClick={() => setShown(index)}
          >
            {name}
            {mark}
          </button>
        ))}
      </div>
      {tabs.map(({ name, panel }, index) => (
        <Activity key={name} mode={index === shown ? 'visible' : 'hidden'}>
          <div
            role="tabpanel"
            id={`${id}panel${index}`}
            aria-labelledby={`${id}tab${index}`}
            className="-mx-1.5 -mb-1.5 flex min-h-0 flex-1 flex-col overflow-auto px-1.5 pb-1.5"
          >
            {panel}
          </div>
        </Activity>
      ))}
    </>
  );
}
