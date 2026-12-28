import type { ReactNode } from 'react';
import type { IconType } from 'react-icons';
import {
  LuEraser,
  LuPaintBucket,
  LuPencil,
  LuPipette,
  LuRectangleHorizontal,
  LuRedo2,
  LuSlash,
  LuUndo2,
} from 'react-icons/lu';
import { tv } from 'tailwind-variants/lite';

export const DRAWING_TOOLS = [
  [
    ['pencil', 'Pencil', 'N', LuPencil],
    ['fill', 'Fill', 'Shift+B', LuPaintBucket],
    ['eraser', 'Eraser', 'Shift+E', LuEraser],
  ],
  [
    ['line', 'Line', 'L', LuSlash],
    ['rectangle', 'Rectangle', 'U', LuRectangleHorizontal],
  ],
] as const;
const STEPS = [
  ['undo', 'Undo', 'Ctrl+Z', LuUndo2],
  ['redo', 'Redo', 'Ctrl+Y', LuRedo2],
] as const;
const groupRow = tv({
  base: 'flex gap-1 *:not-last:border-r *:not-last:border-line *:not-last:pr-1',
  variants: {
    isBar: {
      true: 'col-span-full -mx-(--workspace-gap) -mt-(--workspace-gap) box-border h-(--toolbar-height) border-b border-line bg-white px-(--workspace-gap) py-1',
    },
  },
});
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

export type Step = (typeof STEPS)[number][0];
type Group<Name extends string> = readonly (readonly [name: Name, label: string, shortcut: string, icon: IconType])[];
interface ButtonState {
  isPressed?: boolean;
  disabled: boolean;
  refusal?: string;
  onClick: () => void;
}

interface Props<Tool extends string> {
  tools: readonly Group<Tool>[];
  tool: Tool;
  disabled: boolean;
  refusalOf?: (tool: Tool) => string | undefined;
  canUndo: boolean;
  canRedo: boolean;
  onSelect: (tool: Tool) => void;
  onStep: (step: Step) => void;
  children?: ReactNode;
}
export function Tools<Tool extends string>(props: Props<Tool>) {
  return (
    <div role="group" aria-label="Tools" className={groupRow({ isBar: true })}>
      <ToolGroup group={STEPS} stateOf={(step) => stepState(step, props)} />
      {props.tools.map((group) => (
        <ToolGroup key={group[0][0]} group={group} stateOf={(name) => toolState(name, props)} />
      ))}
      {props.children}
    </div>
  );
}

interface SelectionToolsProps<Action extends string> {
  actions: readonly Group<Action>[];
  stateOf: (action: Action) => ButtonState;
}
export function SelectionTools<Action extends string>({ actions, stateOf }: SelectionToolsProps<Action>) {
  return (
    <div role="group" aria-label="Selection tools" className={groupRow()}>
      {actions.map((group) => (
        <ToolGroup key={group[0][0]} group={group} stateOf={stateOf} />
      ))}
    </div>
  );
}

export function pressToolKey<Tool extends string>(event: KeyboardEvent, props: Props<Tool>) {
  const shortcut = shortcutOf(event);
  const step = shortcut === 'Ctrl+Shift+Z' ? 'redo' : nameOf(STEPS, shortcut);
  const name = nameOf(props.tools.flat(), shortcut);
  const state = step ? stepState(step, props) : name && toolState(name, props);
  if (!state) return;
  event.preventDefault();
  if (!state.disabled) state.onClick();
}

export function shortcutOf({ ctrlKey, metaKey, shiftKey, key }: KeyboardEvent) {
  const name = key.length === 1 ? key.toUpperCase() : key;
  return (ctrlKey || metaKey ? 'Ctrl+' : '') + (shiftKey ? 'Shift+' : '') + name;
}

export function nameOf<Name extends string>(group: Group<Name>, shortcut: string) {
  return group.find(([, , key]) => key === shortcut)?.[0];
}

export function pickerTool(label: string) {
  return ['picker', label, 'O', LuPipette] as const;
}

function stepState<Tool extends string>(step: Step, { canUndo, canRedo, onStep }: Props<Tool>): ButtonState {
  return { disabled: !(step === 'undo' ? canUndo : canRedo), onClick: () => onStep(step) };
}

function toolState<Tool extends string>(name: Tool, { tool, disabled, refusalOf, onSelect }: Props<Tool>): ButtonState {
  const refusal = refusalOf?.(name);
  return { isPressed: name === tool, disabled: disabled || !!refusal, refusal, onClick: () => onSelect(name) };
}

interface ToolGroupProps<Name extends string> {
  group: Group<Name>;
  stateOf: (name: Name) => ButtonState;
}
function ToolGroup<Name extends string>({ group, stateOf }: ToolGroupProps<Name>) {
  return (
    <div className="flex gap-0.5">
      {group.map(([name, label, shortcut, Icon]) => {
        const { isPressed, disabled, refusal, onClick } = stateOf(name);
        const title = shortcut ? `${label} (${shortcut})` : label;
        return (
          <button
            key={name}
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
      })}
    </div>
  );
}
