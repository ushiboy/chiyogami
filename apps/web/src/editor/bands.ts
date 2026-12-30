import type { FrameRange } from './core';

interface Span {
  first: number;
  last: number;
}

export type Band = Span & { name: string; label: string };

export function rangeBands(ranges: FrameRange[], frames: string[]): Band[] {
  return ranges.map(({ name, from, to }) => {
    const first = frames.indexOf(from);
    const last = frames.indexOf(to);
    return { name, first, last, label: `${name} · ${first + 1}${last > first ? `–${last + 1}` : ''}` };
  });
}

export function frameLabel(index: number, durationsMs: Uint32Array) {
  return `${index + 1} · ${durationsMs[index]} ms`;
}

export function bandRows(spans: Span[]) {
  const ends: number[] = [];
  const rows: number[] = [];
  const outerFirst = [...spans.entries()].toSorted(([, a], [, b]) => a.first - b.first || b.last - a.last);
  for (const [index, { first, last }] of outerFirst) {
    const reused = ends.findIndex((end) => end < first);
    const row = reused < 0 ? ends.length : reused;
    ends[row] = last;
    rows[index] = row + 1;
  }
  return rows;
}
