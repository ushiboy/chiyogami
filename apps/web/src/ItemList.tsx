import { Fragment, type ReactNode, useCallback, useRef } from 'react';
import { NavLink } from 'react-router';

import { counted, type Asset } from './editor/core';
import { fittedSize, type Size } from './editor/viewport';
import { useVisiblePictures } from './useVisiblePictures';

const SECTIONS = [
  ['image', 'Images'],
  ['map', 'Maps'],
] as const;

interface Props {
  items: Asset[];
  className: string;
  picture: Size;
  onError: (message: string) => void;
  children?: (item: Asset) => ReactNode;
}
export function ItemList({ items, className, picture, onError, children }: Props) {
  const lists = useRef<HTMLDivElement>(null);
  const pictureOf = useCallback(
    (id: string) => {
      const item = items.find((other) => other.id === id);
      return { width: 0, height: 0, ...item, pixels: item?.pixels() ?? new Uint8Array() };
    },
    [items],
  );
  useVisiblePictures(lists, pictureOf, onError);
  const sections = sectionsOf(items);
  const showHeadings = sections.some(({ kind }) => kind === 'map');
  return (
    <div ref={lists} className="lists">
      {sections.map(({ kind, heading, shown }) => (
        <Fragment key={kind}>
          {showHeadings && <h3>{heading}</h3>}
          <ul className={className}>
            {shown.map((item) => (
              <li key={item.id}>
                <NavLink to={pathOf(item)}>
                  <span className="thumbnail">
                    <canvas
                      aria-hidden="true"
                      data-picture={item.id}
                      style={fittedSize(item, picture)}
                      width={0}
                      height={0}
                    />
                  </span>
                  <strong title={item.name}>{item.name}</strong>
                  <small>{item.facts}</small>
                </NavLink>
                {children?.(item)}
              </li>
            ))}
          </ul>
        </Fragment>
      ))}
    </div>
  );
}

export function pathOf({ kind, id }: Pick<Asset, 'kind' | 'id'>) {
  return `/${kind}s/${id}`;
}

export function summaryOf(items: Asset[]) {
  return sectionsOf(items)
    .map(({ kind, shown }) => counted(shown.length, kind))
    .join(' · ');
}

function sectionsOf(items: Asset[]) {
  return SECTIONS.map(([kind, heading]) => ({
    kind,
    heading,
    shown: items.filter((item) => item.kind === kind),
  })).filter(({ shown }) => shown.length > 0);
}
