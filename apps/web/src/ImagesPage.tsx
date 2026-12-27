import { generatePath, Link } from 'react-router';

import type { WasmEditor } from './editor/core';
import { Files, projectName, type Props as FilesProps } from './Files';
import { PictureCanvas } from './PictureCanvas';

export const IMAGE_ROUTE = '/images/:id';
const LARGEST_WIDTH_PX = 168;
const LARGEST_HEIGHT_PX = 128;

interface Props extends Omit<FilesProps, 'actions'> {
  sessionId: number;
}
export function ImagesPage({ sessionId, ...files }: Props) {
  const { editor, onError } = files;
  const name = projectName(editor);
  const width = editor.width();
  const height = editor.height();
  const frameCount = editor.frames().length;
  const fit = Math.min(LARGEST_WIDTH_PX / width, LARGEST_HEIGHT_PX / height);
  return (
    <div className="images-page">
      <div className="bar">
        <h2 title={name}>{name}</h2>
        <span>1 image</span>
        <Files actions={['PNG']} {...files} />
      </div>
      <ul className="cards">
        <li>
          <Link to={imagePath(editor)}>
            <span className="thumbnail">
              <PictureCanvas
                key={sessionId}
                width={width}
                height={height}
                scale={fit > 1 ? Math.floor(fit) : fit}
                pixels={() => editor.frameRgba(0)}
                onError={onError}
              />
            </span>
            <strong title={name}>{name}</strong>
            <small>
              {width} × {height} px · {frameCount} {frameCount === 1 ? 'frame' : 'frames'}
            </small>
          </Link>
        </li>
      </ul>
    </div>
  );
}

export function imagePath(editor: WasmEditor) {
  return generatePath(IMAGE_ROUTE, { id: editor.imageId() });
}
