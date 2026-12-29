import { type KeyboardEvent, type ToggleEvent, useId } from 'react';
import { LuEllipsisVertical } from 'react-icons/lu';

import { IconButton } from './IconButton';

interface Item {
  label: string;
  disabled?: boolean;
  onChoose: () => void;
}

interface Props {
  label: string;
  disabled: boolean;
  groups: Item[][];
}
export function Menu({ label, disabled, groups }: Props) {
  const id = useId();
  return (
    <>
      <IconButton label={label} icon={LuEllipsisVertical} menuId={id} disabled={disabled} />
      <div
        id={id}
        popover="auto"
        role="menu"
        aria-label={label}
        className="inset-auto m-0 min-w-42 rounded-md border border-line bg-white px-0 py-1 shadow-lg [color:inherit] [position-area:bottom_span-left] [position-try-fallbacks:flip-block]"
        onToggle={focusFirstItem}
        onKeyDown={pressKey}
        onMouseDown={(event) => event.preventDefault()}
      >
        {groups.map((items) => (
          <div
            key={items[0].label}
            role="group"
            className="not-first:mt-1 not-first:border-t not-first:border-line not-first:pt-1"
          >
            {items.map(({ label: name, disabled: isRefused, onChoose }) => (
              <button
                key={name}
                role="menuitem"
                tabIndex={-1}
                disabled={isRefused}
                className="block w-full rounded-none border-0 bg-transparent px-3.5 py-1.5 text-left focus-visible:outline-offset-[-3px] enabled:hover:bg-page disabled:opacity-35"
                onClick={(event) => {
                  event.currentTarget.closest<HTMLElement>('[popover]')?.hidePopover();
                  onChoose();
                }}
              >
                {name}
              </button>
            ))}
          </div>
        ))}
      </div>
    </>
  );
}

function focusFirstItem({ newState, currentTarget }: ToggleEvent<HTMLElement>) {
  if (newState === 'open') itemsOf(currentTarget)[0]?.focus();
}

function pressKey(event: KeyboardEvent<HTMLElement>) {
  event.stopPropagation();
  const menu = event.currentTarget;
  if (event.key === 'Tab') {
    event.preventDefault();
    menu.hidePopover();
    return;
  }
  const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
  if (!step) return;
  event.preventDefault();
  const items = itemsOf(menu);
  const current = items.findIndex((item) => item === document.activeElement);
  items.at((current + step) % items.length)?.focus();
}

function itemsOf(menu: HTMLElement) {
  return [...menu.querySelectorAll<HTMLElement>('button:enabled')];
}
