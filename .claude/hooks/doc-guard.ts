import { denyCommitOnce, diffLines, pendingCommit, readHookInput } from './shared.ts';

const DOCS_FOR: Array<[RegExp, string[]]> = [
  [/^crates\/editor-core\//, ['docs/editor-core.md', 'docs/data-model.md', 'docs/file-format.md']],
  [/^crates\/editor-wasm\//, ['docs/architecture.md']],
  [/^crates\/editor-files\//, ['docs/file-format.md']],
  [/^crates\/editor-(mcp|cli)\/|^apps\/web\/src\/webmcp\//, ['docs/ai-integration.md']],
  [/^apps\/web\//, ['docs/ui-design.md']],
  [
    /^(Cargo\.toml|package\.json|pnpm-workspace\.yaml|mise\.toml|rust-toolchain\.toml)$|^(crates|apps)\/[^/]+\/(Cargo\.toml|package\.json)$/,
    ['README.md', 'docs/architecture.md'],
  ],
  [/^\.github\//, ['README.md', 'docs/testing.md']],
];

const DOCS = /^(README\.md|AGENTS\.md|docs\/|\.agents\/)/;

function preCommit(input: { tool_input: { command?: string }; cwd: string }) {
  const commit = pendingCommit(input.tool_input.command ?? '', input.cwd);
  if (!commit) return;
  const paths = [...new Set(diffLines(commit.diff).map((l) => l.path))];
  if (paths.some((p) => DOCS.test(p))) return;
  const code = paths.filter((p) => !p.includes('.test.') && !/^crates\/[^/]+\/tests\//.test(p));
  const docs = [
    ...new Set(code.flatMap((p) => DOCS_FOR.filter(([pattern]) => pattern.test(p)).flatMap(([, names]) => names))),
  ];
  if (docs.length === 0) return;
  denyCommitOnce(
    commit,
    'doc-guard',
    'This commit changes the code but no document. The design in docs/ follows what is built (the "Requirements and design" section of AGENTS.md). ' +
      `Read these against the change and fix what it made untrue: ${docs.join(', ')}. ` +
      'Where the change settled a proposal, rewrite it as what was built; where it settled an open item of docs/decisions.md, move it to the decided items. ' +
      'Only if none of them needs to change, committing again with the same content goes through.',
  );
}

preCommit(readHookInput());
