import { DialogButton, type Props as DialogProps } from './DialogButton';
import type { Item, itemSnapshot, WasmEditor } from './editor/core';
import { ExportForm } from './ExportForm';
import { PictureCanvas } from './PictureCanvas';

const TITLE = 'Export map';
const STEM = 'map';
const PREVIEW = { width: 416, height: 208 };
const LIST = new Intl.ListFormat('en');

interface Props extends Pick<DialogProps, 'disabled' | 'onOpen'> {
  editor: WasmEditor;
  item: Item;
  state: ReturnType<typeof itemSnapshot>;
}
export function MapExportDialog({ disabled, onOpen, ...form }: Props) {
  return (
    <DialogButton title={TITLE} disabled={disabled} onOpen={onOpen}>
      {(close) => <MapForm {...form} close={close} />}
    </DialogButton>
  );
}

function MapForm({ editor, item, state, close }: Omit<Props, keyof DialogProps> & { close: () => void }) {
  const { id: map, name, size, width, height, pixels } = item;
  const { layers, revision } = state;
  const names = editor.mapFileNames(map, STEM);
  const [picture] = names;
  const images = editor.mapImages(map);
  const hidden = layers.filter(({ visible }) => !visible).map((layer) => layer.name);
  return (
    <ExportForm title={TITLE} editor={editor} item={map} files={() => editor.mapFiles(map, STEM)} close={close}>
      {({ archive, issue, onIssue }) => (
        <>
          <p>
            {name} · {size}
          </p>
          <div className="map-preview">
            <PictureCanvas
              key={String(revision)}
              label="Map preview"
              width={width}
              height={height}
              box={PREVIEW}
              pixels={pixels}
              onError={onIssue}
            />
          </div>
          <p>{archive} contains:</p>
          <ul>
            <li>
              {names.at(-1)}: the map for Tiled, with{' '}
              {layers.length === 1 ? 'its layer' : `all ${layers.length} layers`}
            </li>
            <li>{picture}: the visible layers as one picture</li>
            {images.map((image, index) => (
              <li key={image}>
                {names[index + 1]}: the tiles of {editor.itemName(image)}
              </li>
            ))}
          </ul>
          {!images.length && <p>No tiles are placed, so {picture} is empty.</p>}
          {hidden.length > 0 && (
            <p>
              {hidden.length === 1
                ? `Layer ${hidden[0]} is hidden, so it is`
                : `Layers ${LIST.format(hidden)} are hidden, so they are`}{' '}
              not in {picture}.
            </p>
          )}
          {issue && <p role="alert">{issue}</p>}
        </>
      )}
    </ExportForm>
  );
}
