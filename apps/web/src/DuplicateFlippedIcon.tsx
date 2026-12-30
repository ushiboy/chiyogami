import { IconBase, type IconBaseProps } from 'react-icons';

const LUCIDE_STROKE = {
  viewBox: '0 0 24 24',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: '2',
  strokeLinecap: 'round',
  strokeLinejoin: 'round',
};

export function DuplicateFlippedIcon(props: IconBaseProps) {
  return (
    <IconBase attr={LUCIDE_STROKE} {...props}>
      <rect width="14" height="14" x="8" y="8" rx="2" ry="2" />
      <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
      <path d="M11 15h8" />
      <path d="m13 13-2 2 2 2" />
      <path d="m17 13 2 2-2 2" />
    </IconBase>
  );
}
