import { generatePath, Link } from 'react-router';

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
  const [image] = editor.images();
  const width = editor.width(image);
  const height = editor.height(image);
  const frameCount = editor.frames(image).length;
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
          <Link to={imagePath(image)}>
            <span className="thumbnail">
              <PictureCanvas
                key={sessionId}
                width={width}
                height={height}
                scale={fit > 1 ? Math.floor(fit) : fit}
                pixels={() => editor.frameRgba(image, 0)}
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

export function imagePath(id: string) {
  return generatePath(IMAGE_ROUTE, { id });
}
