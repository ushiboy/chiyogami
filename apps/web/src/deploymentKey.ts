export function deploymentKey(name = 'chiyogami') {
  return `${name}:${import.meta.env.BASE_URL.replace(/\/$/u, '')}`;
}
