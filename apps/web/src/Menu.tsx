import { type KeyboardEvent, type RefObject, type ToggleEvent, useId, useRef } from 'react';
import { LuChevronDown, LuEllipsisVertical } from 'react-icons/lu';
import { tv } from 'tailwind-variants/lite';

import { IconButton } from './IconButton';

const popover = tv({
  base: 'inset-auto m-0 min-w-42 rounded-md border border-line bg-white px-0 py-1 shadow-lg [color:inherit] [position-try-fallbacks:flip-block]',
  variants: {
    align: {
      left: '[position-area:bottom_span-right]',
      right: '[position-area:bottom_span-left]',
    },
  },
});

interface Item {
  label: string;
  disabled?: boolean;
  onChoose: (trigger: HTMLButtonElement | null) => void;
}

interface Props {
  label: string;
  trigger?: string;
  triggerRef?: RefObject<HTMLButtonElement | null>;
  disabled?: boolean;
  groups: Item[][];
}
export function Menu({ label, trigger, triggerRef, disabled = false, groups }: Props) {
  const id = useId();
  const ownButton = useRef<HTMLButtonElement>(null);
  const button = triggerRef ?? ownButton;
  return (
    <>
      {trigger ? (
        <button
          ref={button}
          aria-haspopup="menu"
          popoverTarget={id}
          disabled={disabled}
          className="inline-flex items-center gap-1 border-transparent bg-transparent px-2.5 py-1.5 enabled:hover:bg-page disabled:opacity-35"
        >
          {trigger}
          <LuChevronDown aria-hidden="true" className="size-3.5" />
        </button>
      ) : (
        <IconButton ref={button} label={label} icon={LuEllipsisVertical} menuId={id} disabled={disabled} />
      )}
      <div
        id={id}
        popover="auto"
        role="menu"
        aria-label={label}
        className={popover({ align: trigger ? 'left' : 'right' })}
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
                  onChoose(button.current);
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
