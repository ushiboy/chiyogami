export function deploymentKey(name: string) {
  return `${name}:${import.meta.env.BASE_URL.replace(/\/$/u, '')}`;
}
