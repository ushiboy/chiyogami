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
      false: 'bg-transparent enabled:hover:bg-page',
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

export interface Props extends ButtonState {
  label: string;
  shortcut?: string;
  title?: string;
  icon: IconType;
  size?: 'bar' | 'row' | 'swatch';
  isExpanded?: boolean;
}
export function IconButton({
  label,
  shortcut,
  title = shortcut ? `${label} (${shortcut})` : label,
  icon: Icon,
  size,
  isPressed,
  isExpanded,
  disabled,
  refusal,
  onClick,
}: Props) {
  return (
    <button
      aria-label={label}
      aria-pressed={isPressed}
      aria-expanded={isExpanded}
      title={refusal ? `${title} — ${refusal}` : title}
      disabled={disabled}
      className={iconButton({ size, isPressed })}
      onClick={onClick}
    >
      <Icon />
    </button>
  );
}
