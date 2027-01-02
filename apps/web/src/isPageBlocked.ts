export function isPageBlocked() {
  return !!document.querySelector('dialog[open], [inert]');
}
