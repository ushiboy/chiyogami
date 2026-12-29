export function reveal(list: HTMLElement | null, item: Element | null | undefined) {
  if (!item || !list) return;
  const bounds = list.getBoundingClientRect();
  const { top, bottom, left, right } = item.getBoundingClientRect();
  if (left < bounds.left) list.scrollLeft += Math.floor(left - bounds.left);
  else if (right > bounds.right) list.scrollLeft += Math.ceil(right - bounds.right);
  if (top < bounds.top) list.scrollTop += Math.floor(top - bounds.top);
  else if (bottom > bounds.bottom) list.scrollTop += Math.ceil(bottom - bounds.bottom);
}
