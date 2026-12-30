import type { MouseEventHandler, Ref } from 'react';
import type { IconType } from 'react-icons';
import { tv } from 'tailwind-variants/lite';

const iconButton = tv({
  base: 'grid shrink-0 place-items-center border-transparent p-0 disabled:opacity-35',
  variants: {
    size: {
      bar: 'size-8 *:size-4.5',
      row: 'size-6 *:size-4',
      swatch: 'aspect-square *:size-4',
    },
    isPressed: {
      true: 'bg-accent text-white',
      false: 'bg-transparent enabled:hover:bg-page enabled:active:bg-line',
    },
  },
  defaultVariants: { size: 'bar', isPressed: false },
});

export interface ButtonState {
  isPressed?: boolean;
  disabled?: boolean;
  refusal?: string;
  onClick: () => void;
}

export interface Props extends Omit<ButtonState, 'onClick'> {
  ref?: Ref<HTMLButtonElement>;
  label: string;
  shortcut?: string;
  title?: string;
  icon: IconType;
  size?: 'bar' | 'row' | 'swatch';
  isExpanded?: boolean;
  menuId?: string;
  onClick?: MouseEventHandler;
}
export function IconButton({
  ref,
  label,
  shortcut,
  title = shortcut ? `${label} (${shortcut})` : label,
  icon: Icon,
  size,
  isPressed,
  isExpanded,
  menuId,
  disabled,
  refusal,
  onClick,
}: Props) {
  return (
    <button
      ref={ref}
      aria-label={label}
      aria-pressed={isPressed}
      aria-expanded={isExpanded}
      aria-haspopup={menuId ? 'menu' : undefined}
      popoverTarget={menuId}
      title={refusal ? `${title} — ${refusal}` : title}
      disabled={disabled}
      className={iconButton({ size, isPressed })}
      onClick={onClick}
    >
      <Icon />
    </button>
  );
}
