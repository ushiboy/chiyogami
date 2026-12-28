import type { IconType } from 'react-icons';
import { tv } from 'tailwind-variants/lite';

const iconButton = tv({
  base: 'grid size-8 shrink-0 place-items-center border-transparent p-0 *:size-4.5 disabled:opacity-35',
  variants: {
    isPressed: {
      true: 'bg-accent text-white',
      false: 'bg-transparent enabled:hover:bg-page',
    },
  },
  defaultVariants: { isPressed: false },
});

export interface ButtonState {
  isPressed?: boolean;
  disabled: boolean;
  refusal?: string;
  onClick: () => void;
}

interface Props extends ButtonState {
  label: string;
  shortcut: string;
  icon: IconType;
}
export function IconButton({ label, shortcut, icon: Icon, isPressed, disabled, refusal, onClick }: Props) {
  const title = shortcut ? `${label} (${shortcut})` : label;
  return (
    <button
      aria-label={label}
      aria-pressed={isPressed}
      title={refusal ? `${title} — ${refusal}` : title}
      disabled={disabled}
      className={iconButton({ isPressed })}
      onClick={onClick}
    >
      <Icon />
    </button>
  );
}
