export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function additionIssue(noun: string, count: number, error: unknown) {
  return `Cannot add another ${noun} (${count} present) — ${messageOf(error)}`;
}
