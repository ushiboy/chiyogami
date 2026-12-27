export function reveal(list: HTMLElement | null, index: number) {
  const item = list?.children.item(index);
  if (!item || !list) return;
  const bounds = list.getBoundingClientRect();
  const { top, bottom, left, right } = item.getBoundingClientRect();
  if (left < bounds.left) list.scrollLeft += left - bounds.left;
  else if (right > bounds.right) list.scrollLeft += right - bounds.right;
  if (top < bounds.top) list.scrollTop += top - bounds.top;
  else if (bottom > bounds.bottom) list.scrollTop += bottom - bounds.bottom;
}
