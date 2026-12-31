import { type ReactNode, useLayoutEffect, useRef } from 'react';
import { LuPencil, LuPlus } from 'react-icons/lu';
import { tv } from 'tailwind-variants/lite';

import { DialogButton, type Props as DialogProps } from './DialogButton';
import { type FormProps, ItemForm } from './ItemDialogs';
import { additionIssue, messageOf } from './messageOf';
import { reveal } from './reveal';
import { useFocusAfterDeletion } from './useFocusAfterDeletion';

const swatch = tv({
  base: 'box-border aspect-square rounded-[4px] border border-line p-0',
  variants: {
    isTransparent: { true: 'bg-[linear-gradient(135deg,white_47%,#c44_48%_52%,white_53%)]' },
    isPressed: { true: 'shadow-[0_0_0_2px_white,0_0_0_4px_var(--color-accent)]' },
  },
});

type Channels = [r: number, g: number, b: number, a: number];

interface Props extends Pick<DialogProps, 'onOpen'> {
  colors: string[];
  color: number;
  /** How often the chosen color was deleted by an edit from outside. Its open dialog closes then, instead of editing the next color. */
  lostColors: number;
  note: ReactNode;
  disabled: boolean;
  onSelect: (index: number) => void;
  onAdd: (...channels: Channels) => void;
  onEdit: (...channels: Channels) => void;
  onDelete: () => void;
  onError: (message: string) => void;
}
export function Palette(props: Props) {
  const { colors, color, lostColors, note, disabled, onOpen, onSelect, onAdd, onEdit, onDelete, onError } = props;
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => reveal(list.current, list.current?.children[color]), [color]);
  const focusAfterDeletion = useFocusAfterDeletion(() => list.current?.querySelector('button'));
  const isTransparent = color === 0;
  const value = colors[color];
  const dialog = { value, onOpen, onError };
  return (
    <fieldset disabled={disabled} className="min-h-0 flex-initial">
      <legend>
        Palette
        {note}
      </legend>
      <div role="group" aria-label="Current color" className="flex h-8 shrink-0 items-center gap-2 px-1.5 leading-4">
        <span className={swatch({ isTransparent, class: 'w-7' })} style={{ backgroundColor: '#' + value }} />
        <strong>{color}</strong>
        <span className="mr-auto">{isTransparent ? 'Transparent · fixed' : `#${value.toUpperCase()}`}</span>
        <ColorDialog
          key={`${isTransparent} ${lostColors}`}
          {...dialog}
          title="Edit color"
          icon={LuPencil}
          disabled={isTransparent}
          action="Save changes"
          onSubmit={onEdit}
          deletion={{
            action: 'Delete color',
            onDelete(event) {
              onDelete();
              if (colors.length === 2) focusAfterDeletion(event);
            },
          }}
        />
      </div>
      <div
        ref={list}
        className="grid min-h-0 grid-cols-[repeat(auto-fill,minmax(21px,1fr))] content-start gap-1.5 overflow-auto p-1.5"
      >
        {colors.map((entry, index) => (
          <button
            key={index}
            aria-label={`Color ${index}`}
            aria-pressed={color === index}
            className={swatch({ isTransparent: index === 0, isPressed: color === index })}
            style={{ backgroundColor: '#' + entry }}
            onClick={() => onSelect(index)}
          />
        ))}
        <ColorDialog
          {...dialog}
          title="Add color"
          icon={LuPlus}
          size="swatch"
          action="Add color"
          onSubmit={onAdd}
          issueOf={(error) => additionIssue('color', colors.length, error)}
        />
      </div>
    </fieldset>
  );
}

interface ColorDialogProps extends Omit<DialogProps, 'children'>, Pick<FormProps, 'deletion'> {
  action: string;
  value: string;
  onSubmit: (...channels: Channels) => void;
  issueOf?: (error: unknown) => string;
  onError: (message: string) => void;
}
function ColorDialog(props: ColorDialogProps) {
  const { action, value, onSubmit, issueOf = messageOf, deletion, onError, ...opener } = props;
  function submit(form: FormData) {
    const [r, g, b] = Uint8Array.fromHex(String(form.get('rgb')).slice(1));
    try {
      onSubmit(r, g, b, parseFloat(String(form.get('alpha'))));
    } catch (error) {
      const isAlpha = error instanceof Error && error.name === 'InvalidNumber';
      throw new Error(isAlpha ? `Alpha (0–255) — ${messageOf(error)}` : issueOf(error), { cause: error });
    }
  }
  return (
    <DialogButton {...opener}>
      {(close) => (
        <ItemForm
          title={opener.title}
          action={action}
          onSubmit={submit}
          deletion={deletion}
          close={close}
          onError={onError}
        >
          <div className="pair">
            <label>
              RGB
              <input autoFocus type="color" name="rgb" className="h-9" defaultValue={'#' + value.slice(0, 6)} />
            </label>
            <label>
              Alpha
              <input type="number" step="any" name="alpha" defaultValue={parseInt(value.slice(6), 16)} />
            </label>
          </div>
        </ItemForm>
      )}
    </DialogButton>
  );
}
