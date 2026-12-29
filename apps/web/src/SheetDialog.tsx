import { strToU8 } from 'fflate';
import { useState } from 'react';

import { Dialog } from './DialogButton';
import type { WasmEditor } from './editor/core';
import { ExportForm } from './ExportForm';
import { messageOf } from './messageOf';
import { PictureCanvas } from './PictureCanvas';

const TITLE = 'Export sheet';
const PNG_NAME = 'sheet.png';
const JSON_NAME = 'sheet.json';

interface Props {
  editor: WasmEditor;
  image: string;
  frameCount: number;
  close: () => void;
}
export function SheetDialog(form: Props) {
  return (
    <Dialog title={TITLE} close={form.close}>
      <SheetForm {...form} />
    </Dialog>
  );
}

function SheetForm({ editor, image, frameCount, close }: Props) {
  const [text, setText] = useState('');
  const columns = text.trim() ? Number(text) : undefined;
  const { layout, refusal } = arrange(editor, image, columns);
  return (
    <ExportForm
      title={TITLE}
      editor={editor}
      item={image}
      files={() => {
        const [png, json] = editor.sheetFiles(image, columns, PNG_NAME);
        return [
          [PNG_NAME, png],
          [JSON_NAME, strToU8(json)],
        ];
      }}
      disabled={!layout}
      note="PNG + JSON"
      close={close}
    >
      {({ isExporting, issue, onIssue }) => (
        <>
          <p>
            {frameCount} frames · {editor.width(image)} × {editor.height(image)} px each
          </p>
          <label>
            Columns
            <input
              autoFocus
              inputMode="numeric"
              disabled={isExporting}
              value={text}
              onChange={(event) => {
                setText(event.target.value);
                onIssue('');
              }}
            />
          </label>
          <p>Leave blank for one row with automatic wrapping.</p>
          <div className="sheet-preview">
            {layout && (
              <>
                <PictureCanvas
                  key={layout.columns}
                  label="Sheet preview"
                  width={layout.width}
                  height={layout.height}
                  pixels={() => editor.sheetRgba(image, columns)}
                  onError={onIssue}
                />
                <strong>{describe(layout)}</strong>
              </>
            )}
          </div>
          {issue || refusal ? (
            <p role="alert">{issue || refusal}</p>
          ) : (
            <p>Enter a whole number from 1 to {frameCount}. Other values disable export.</p>
          )}
        </>
      )}
    </ExportForm>
  );
}

function arrange(editor: WasmEditor, image: string, chosen: number | undefined) {
  try {
    const [columns, rows, width, height] = editor.sheetLayout(image, chosen);
    return { layout: { columns, rows, width, height } };
  } catch (error) {
    return { refusal: messageOf(error) };
  }
}

function describe({ columns, rows, width, height }: NonNullable<ReturnType<typeof arrange>['layout']>) {
  const [across, down] = [columns === 1 ? 'column' : 'columns', rows === 1 ? 'row' : 'rows'];
  return `${columns} ${across} × ${rows} ${down} · ${width} × ${height} px`;
}
