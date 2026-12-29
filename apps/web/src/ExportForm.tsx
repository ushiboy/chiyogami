import { type ZippableFile, zipSync } from 'fflate';
import { type ReactNode, useEffect, useEffectEvent, useState } from 'react';

import { Dialog } from './DialogButton';
import type { WasmEditor } from './editor/core';
import { downloadBlob, exportStem } from './Files';
import { messageOf } from './messageOf';

interface Shown {
  archive: string;
  isExporting: boolean;
  issue: string;
  onIssue: (message: string) => void;
}
interface Props {
  title: string;
  editor: WasmEditor;
  item: string;
  files: () => [name: string, contents: Uint8Array][];
  disabled?: boolean;
  note?: string;
  close: () => void;
  children: (shown: Shown) => ReactNode;
}
export function ExportForm({ title, editor, item, files, disabled, note, close, children }: Props) {
  const [isExporting, setExporting] = useState(false);
  const [issue, setIssue] = useState('');
  const archive = exportStem(editor, item) + '.zip';
  const exportZip = useEffectEvent(() => {
    try {
      const entries = files().map(([name, contents]): [string, ZippableFile] => [
        name,
        name.endsWith('.png') ? [contents, { level: 0 }] : contents,
      ]);
      downloadBlob(new Blob([zipSync(Object.fromEntries(entries))], { type: 'application/zip' }), archive);
      close();
    } catch (error) {
      setIssue(messageOf(error));
      setExporting(false);
    }
  });
  useEffect(() => (isExporting ? afterNextPaint(() => exportZip()) : undefined), [isExporting]);
  return (
    <Dialog title={title} close={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          setIssue('');
          setExporting(true);
        }}
      >
        <h2>{title}</h2>
        {children({ archive, isExporting, issue, onIssue: setIssue })}
        <div className="dialog-actions">
          {note && (
            <span>
              {archive} · {note}
            </span>
          )}
          <button type="button" onClick={close}>
            Cancel
          </button>
          <button disabled={isExporting || disabled}>{isExporting ? 'Exporting…' : 'Export ZIP'}</button>
        </div>
      </form>
    </Dialog>
  );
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
