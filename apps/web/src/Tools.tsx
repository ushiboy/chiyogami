export const DRAWING_TOOLS = [
  ['pencil', 'Pencil', 'N'],
  ['eraser', 'Eraser', 'Shift+E'],
  ['line', 'Line', 'L'],
  ['rectangle', 'Rectangle', 'U'],
  ['fill', 'Fill', 'Shift+B'],
] as const;

export type Step = 'undo' | 'redo';

interface Props<Tool extends string> {
  tools: readonly (readonly [name: Tool, label: string, key: string])[];
  tool: Tool;
  disabled: boolean;
  refusalOf?: (tool: Tool) => string | undefined;
  canUndo: boolean;
  canRedo: boolean;
  onSelect: (tool: Tool) => void;
  onStep: (step: Step) => void;
}
export function Tools<Tool extends string>(props: Props<Tool>) {
  const { tools, tool, disabled, refusalOf, canUndo, canRedo, onSelect, onStep } = props;
  return (
    <>
      <div className="history">
        <button disabled={!canUndo} onClick={() => onStep('undo')}>
          Undo
        </button>
        <button disabled={!canRedo} onClick={() => onStep('redo')}>
          Redo
        </button>
      </div>
      <div className="tools">
        {tools.map(([name, label, key]) => {
          const refusal = refusalOf?.(name);
          return (
            <button
              key={name}
              aria-pressed={name === tool}
              disabled={disabled || !!refusal}
              title={refusal}
              onClick={() => onSelect(name)}
            >
              {label}
              <kbd aria-hidden="true">{key}</kbd>
            </button>
          );
        })}
      </div>
    </>
  );
}

export function pressToolKey<Tool extends string>(event: KeyboardEvent, props: Props<Tool>) {
  const { tools, disabled, refusalOf, canUndo, canRedo, onSelect, onStep } = props;
  const shortcut = shortcutOf(event);
  if (event.ctrlKey || event.metaKey) {
    const step = shortcut === 'Z' ? 'undo' : shortcut === 'Y' || shortcut === 'Shift+Z' ? 'redo' : undefined;
    if (!step) return;
    event.preventDefault();
    if (step === 'undo' ? canUndo : canRedo) onStep(step);
    return;
  }
  const [name] = tools.find(([, , key]) => key === shortcut) ?? [];
  if (!name) return;
  event.preventDefault();
  if (!disabled && !refusalOf?.(name)) onSelect(name);
}

export function shortcutOf(event: KeyboardEvent) {
  return (event.shiftKey ? 'Shift+' : '') + event.key.toUpperCase();
}
