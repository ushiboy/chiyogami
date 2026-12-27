import { strToU8, zipSync } from 'fflate';
import { useEffect, useEffectEvent, useState } from 'react';

import { DialogButton, type Props as DialogProps } from './DialogButton';
import type { WasmEditor } from './editor/core';
import { downloadBlob, exportStem } from './Files';
import { messageOf } from './messageOf';
import { PictureCanvas } from './PictureCanvas';

const PNG_NAME = 'sheet.png';
const JSON_NAME = 'sheet.json';

interface Props extends Pick<DialogProps, 'disabled' | 'onOpen'> {
  editor: WasmEditor;
  image: string;
  frameCount: number;
}
export function SheetDialog({ disabled, onOpen, ...form }: Props) {
  return (
    <DialogButton title="Export sheet" disabled={disabled} onOpen={onOpen}>
      {(close) => <SheetForm {...form} close={close} />}
    </DialogButton>
  );
}

function SheetForm({ editor, image, frameCount, close }: Omit<Props, keyof DialogProps> & { close: () => void }) {
  const [text, setText] = useState('');
  const [isExporting, setExporting] = useState(false);
  const [failure, setFailure] = useState('');
  const columns = text.trim() ? Number(text) : undefined;
  const arrangement = arrange(editor, image, columns);
  const issue = failure || arrangement.issue;
  const archive = exportStem(editor, image) + '.zip';
  const exportZip = useEffectEvent(() => {
    try {
      const [png, json] = editor.sheetFiles(image, columns, PNG_NAME);
      const zip = zipSync({ [PNG_NAME]: [png, { level: 0 }], [JSON_NAME]: strToU8(json) });
      downloadBlob(new Blob([zip], { type: 'application/zip' }), archive);
      close();
    } catch (error) {
      setFailure(messageOf(error));
      setExporting(false);
    }
  });
  useEffect(() => (isExporting ? afterNextPaint(() => exportZip()) : undefined), [isExporting]);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        setFailure('');
        setExporting(true);
      }}
    >
      <h2>Export sheet</h2>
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
            setFailure('');
          }}
        />
      </label>
      <p>Leave blank for one row with automatic wrapping.</p>
      <div className="sheet-preview">
        {arrangement.layout && (
          <>
            <PictureCanvas
              key={arrangement.layout.columns}
              label="Sheet preview"
              width={arrangement.layout.width}
              height={arrangement.layout.height}
              pixels={() => editor.sheetRgba(image, columns)}
              onError={setFailure}
            />
            <strong>{describe(arrangement.layout)}</strong>
          </>
        )}
      </div>
      {issue ? (
        <p role="alert">{issue}</p>
      ) : (
        <p>Enter a whole number from 1 to {frameCount}. Other values disable export.</p>
      )}
      <div className="dialog-actions">
        <span>{archive} · PNG + JSON</span>
        <button type="button" onClick={close}>
          Cancel
        </button>
        <button disabled={isExporting || !arrangement.layout}>{isExporting ? 'Exporting…' : 'Export ZIP'}</button>
      </div>
    </form>
  );
}

function arrange(editor: WasmEditor, image: string, chosen: number | undefined) {
  try {
    const [columns, rows, width, height] = editor.sheetLayout(image, chosen);
    return { layout: { columns, rows, width, height } };
  } catch (error) {
    return { issue: messageOf(error) };
  }
}

function describe({ columns, rows, width, height }: NonNullable<ReturnType<typeof arrange>['layout']>) {
  const [across, down] = [columns === 1 ? 'column' : 'columns', rows === 1 ? 'row' : 'rows'];
  return `${columns} ${across} × ${rows} ${down} · ${width} × ${height} px`;
}

function afterNextPaint(work: () => void) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const request = requestAnimationFrame(() => {
    timer = setTimeout(work);
  });
  return () => {
    cancelAnimationFrame(request);
    clearTimeout(timer);
  };
}
