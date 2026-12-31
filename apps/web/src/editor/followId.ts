/** The position in `next` of the ID at `position` of `ids`, or of the nearest one before it that is left, or else 0. */
export function followId(ids: string[], position: number, next: string[]) {
  const left = ids.findLast((id, index) => index <= position && next.includes(id));
  return left === undefined ? 0 : next.indexOf(left);
}
