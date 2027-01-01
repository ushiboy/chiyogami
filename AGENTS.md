# Working on this repository

chiyogami is a 2D graphics editor for retro-style game assets (sprites, tilesets, animations, backgrounds and tilemaps), designed for people and external AI agents. All editing rules belong in one Rust core shared by the browser UI (React and TypeScript through WebAssembly), the MCP server and the CLI. The web app runs from static hosting alone.

| Path                   | What it is                                                                                                                                                                                                                                      |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/editor-core/`  | The model, editing commands, validation, history, rendering to RGBA, and codecs. Knows nothing of the DOM, OS files or the network, nor of the transport, server and SDK of MCP; it does hold the reading tool definitions shared with the page |
| `crates/editor-wasm/`  | The wasm-bindgen boundary between the core and the browser                                                                                                                                                                                      |
| `crates/editor-mcp/`   | The MCP server (stdio)                                                                                                                                                                                                                          |
| `crates/editor-files/` | Reading project files within the size limit and saving them, sprite sheets and maps safely, for the CLI and the MCP server                                                                                                                      |
| `crates/editor-cli/`   | The command-line tool                                                                                                                                                                                                                           |
| `apps/web/`            | The React UI, Canvas drawing and WebMCP registration                                                                                                                                                                                            |
| `docs/`                | Requirements and design, in Japanese. [docs/README.md](docs/README.md) is the index                                                                                                                                                             |

[P1](docs/roadmap.md#p1-コア基盤), [P2](docs/roadmap.md#p2-基本webエディタ), [P3](docs/roadmap.md#p3-ai連携), [P4](docs/roadmap.md#p4-ゲーム素材機能) and [P5](docs/roadmap.md#p5-共同編集高度機能) are complete; automatic tiling (REQ-023) and color reduction (REQ-029) are [shelved until needed](docs/decisions.md#見送った要件2027-01-01). The Rust core supports indexed project creation and renaming, basic drawing, rectangular edits with cancellable previews, atomic batches, bounded undo/redo history, layer and palette editing (a color no pixel uses can be deleted, and the later numbers move up), adding, duplicating, deleting and reordering frames, changing how long they are shown, multi-image, multi-layer, multi-frame JSON v5 project I/O (each image has its own palette; with named ranges that can be added, changed and deleted, and follow the frames), adding, renaming and deleting images, cutting an image into numbered tiles, adding, renaming and deleting tilemaps, drawing single tiles or blocks of them on the layers of a map, rendering a map, refusing to delete an image whose tiles are on a map, checking an image against the colors of four old consoles, color picking, PNG import as an image of the project or as a new project (from the page only), and composited PNG export. The web app autosaves the latest committed project in IndexedDB per deployment path and restores it without history. Tabs can edit different images and maps of it at once: a save puts only its own ones into what was saved last, and Web Locks keep each open for editing in one tab. An open map takes in what the others save, with its history. The first session opens an empty screen until a project is created or opened. One page manages the project (through Project and Asset dropdown menus to create, open, rename, or download the project, and to add images, add maps, or import PNGs), lists, renames and deletes its images and maps, and cuts images into tiles, and two others edit one image or one map and lead to the others from a list (with an MCP dropdown menu and connected indicator on all pages); leaving the edit page settles what is in progress and clears the history. It creates empty projects by name, renames them, opens and downloads JSON v5, and exports native-size PNGs and, with several frames, a ZIP of a sprite sheet and its coordinates, or of a map in the JSON form of Tiled with its pictures. It adds, duplicates, deletes, reorders and switches between frames, changes how long each is shown, names ranges of frames, plays all frames or a named range, checks the frame being edited against an old console, and edits the active Wasm project with five drawing tools, color picking, rectangular selection and transforms, an internal clipboard, cancellable previews, layer and palette editing, undo/redo, zoom, pan and keyboard shortcuts. On a map the same tools place one tile or a block of them, chosen from the images cut to its tile size, with a tile picker, layers and undo/redo. The stdio server creates, opens, reads, edits, previews and saves a project, exports its sprite sheets and maps, and undoes and redoes, one step or several at a time; it applies several operations in one call, all or nothing, each an undo step of its own; it opens and writes files only in the directory given with `--dir`. A preview shows one frame or all of them in one picture, and shrinks a map too large for it. The page offers the reading tools (`get_project`, `get_pixels`, `get_tiles`, `preview_image`, `check_console`) for its open project through WebMCP, and `get_console`, which gives the limits and colors of an old console without a project. While a page is connected, the server forwards the reading and editing tools to it, and the page shows and saves each edit at once; an agent edits only what the user can edit on that page, in the one history they share. The tools that create, open, save and export then work on the project of that page too: the server keeps the files and the page the project, creating and opening need the page with the list, and they refuse to replace what was not saved to a file. The page refuses to delete an image or a map for an agent. The server and the CLI work on any image and can add, rename and delete one; they also cut images into tiles, add, rename and delete maps, and place tiles on their layers, and the server reads and previews a map. The page adds, renames and deletes images and maps too and edits each at its own URL; its reading tools read any image or map. The CLI validates projects, checks an image against an old console, applies patches of operations, and exports PNGs, sprite sheets with their coordinates as JSON, and maps in the JSON form of Tiled with their pictures.

## Requirements and design

`docs/requirements.md` is the source of truth for what to build; the other documents in `docs/` describe how, and start as proposals.

- Before implementing, read the REQ the change belongs to and its acceptance criteria. Say which REQ in your plan and in the test names' wording
- Don't settle on your own an item listed as open in `docs/decisions.md`, or a part of a design written as a proposal ("案", "候補", "初期案"). Ask the user, one question at a time
- When implementation settles something, the design follows in the same commit: rewrite the proposal in the design document as what was built, and move a settled open item in `docs/decisions.md` to the decided items with what was chosen
- A change to what is required changes `docs/requirements.md` first, then the design and the tests follow it

## Subtract before you add

When adding a feature, don't pile on more code; reshape the existing code so the new behavior goes in small. After the change, aim for code with the same or a smaller surface that can do a little more than before.

1. **Search first.** Look for similar processing, the same decision, or the same data shape that already exists. If there is one, don't add; use it or extend it
2. **One place per decision.** Don't write the same condition, constant, or calculation in two places. Gather it into a single source and pass the result around
3. **Make it data, not branches.** If the differences between kinds are only differences in values, don't add `if` / `match` arms; move them into a table, enum associated values, or a `const` table (the console profiles are such a table). Don't represent state with scattered `bool`s; make a state enum
4. **Unify on the third.** When the same shape of code is about to appear a third time, unify before adding (the same decision is unified from the second, per 2)
5. **Subtract first.** Remove branches, arguments, flags, and old paths that become unnecessary before adding the new behavior. Remove an old API once its callers have moved; don't keep both
6. **No pass-through layers.** Don't create a wrapper with a single caller, an abstraction with a single implementation, or a function that just passes its arguments through
7. **Don't get ahead of yourself.** Don't add arguments, settings, extension points, or guards that the current requirements in progress don't use
8. **Keep diffs small, but not by duplicating.** A diff that removes duplication may be large

For feature additions and spec changes, follow the [lean-change skill](.agents/skills/lean-change/SKILL.md) before starting and after implementing. The criteria for the post-implementation review follow [.agents/agents/bloat-hunter.md](.agents/agents/bloat-hunter.md).

When a request states something about existing code, or a change crosses the wasm boundary, the project file format, the MCP or CLI contract, or the revision and history rules, follow the [prove-safe skill](.agents/skills/prove-safe/SKILL.md): name the one fact the change is safe because of, and prove it by running the real code.

## Test-driven

The behavior of the app code (Rust in `crates/*/src/` and TypeScript in `apps/*/src/`) is changed with TDD. Follow the [tdd skill](.agents/skills/tdd/SKILL.md) for the steps.

1. **red**: write one behavior you want to change as a failing test, and confirm with `pnpm test` that it fails for the intended reason
2. **green**: write the minimum code to pass the test, and confirm with `pnpm test` that it passes
3. **refactor**: with the tests still passing, tidy the shape according to "Subtract before you add"

- When fixing a bug, also write a test that fails because of that bug first
- Refactoring that doesn't change behavior, and tuning of look and feel (layout, colors, wording), don't need new tests. But confirm `pnpm test` passes before and after the change, and check the look in the browser
- Don't make tests pass by rewriting them to match the implementation, weakening expectations, or skipping them
- Rewrite app code with the Edit / Write tools, not with the shell (`sed` etc.)

`.claude/hooks/tdd-guard.ts` watches this order. It stops you if you try to edit app code before running tests in this session, or after rewriting a test you haven't run yet. It stops once a commit that changes app code without changing tests.

## Comments

As a rule, don't write comments in code. Express what you want to say with names, types, extracted functions, and tests.

Only these 5 may stay:

1. License and copyright headers
2. Explanations of behavior that can't be read from the code and is forced by external constraints (things whose shape we can't change: the browser, Canvas, IndexedDB, wasm-bindgen, the MCP and WebMCP protocols, the PNG format, the consoles a profile imitates, etc.)
3. Instructions to tools (`oxfmt-ignore`, `@vitest-environment` etc.), usage text of a command-line tool, and suppressions of lint findings confirmed to be false positives
4. Doc comments defining the contract of a public API (meaning of arguments, units, ranges, preconditions, side effects that types and names alone don't convey)
5. Links to issues, RFCs, or specs explaining constraints that can't be expressed in code

Don't write these: restatements of the code, separator banners, commented-out code, history of changes, TODOs, excuses for workaround code like "just in case" or "for now".

Before committing, go through each comment in the changed range (the diff against `main` and in-progress changes) and remove any that can't be said to fall under the 5 above. The detailed criteria and process follow [.agents/agents/comment-reaper.md](.agents/agents/comment-reaper.md). Agents that can use skills use the [no-comments skill](.agents/skills/no-comments/SKILL.md).

## Language

- English: everything agents read (this file, rules, skills, subagents, hook messages), code, identifiers, comments, test names, and `README.md`
- `docs/` is written in Japanese

## Documents

A change that makes a document untrue fixes that document in the same commit. [docs/README.md](docs/README.md) lists each document and what it covers; "Requirements and design" above says which one leads. `README.md` gives the overview and the commands; details live in one place each, not repeated.

`.claude/hooks/doc-guard.ts` stops a commit that changes the code but no document once, naming the documents to read against it. If none needs to change, committing again with the same content goes through.

## Coding conventions

Rust follows [.agents/rules/rust.md](.agents/rules/rust.md), TypeScript follows [.agents/rules/typescript.md](.agents/rules/typescript.md). Formatting and conventions a machine can check are left to the tools.

- Format: `pnpm fmt` (rustfmt and oxfmt). `pnpm fmt:check` to only check
- Check: `pnpm lint` (clippy with `-D warnings`, also for the core and wasm crates on `wasm32-unknown-unknown`, oxlint, and `tsc -b`)
- Fix lint findings in code. Suppress only when confirmed to be a false positive (item 3 in "Comments")

`.claude/hooks/style-guard.ts` runs `pnpm fmt:check` and `pnpm lint` before a commit that includes Rust or TypeScript, and stops it if they don't pass.

## Commits

Commit only when the user asks. CI (`.github/workflows/check.yml`) runs the same checks as `pnpm fmt:check`, `pnpm lint`, and `pnpm test`, then builds the web app, installs Chromium and runs `pnpm test:e2e` against that build. For local E2E tests, install Chromium once with `pnpm --filter web exec playwright install --only-shell chromium`, then run `pnpm build --base /some/path/` and `pnpm test:e2e`.

## Where agent files live

- Skills go in `.agents/skills/`, subagent definitions in `.agents/agents/`, and per-file-type conventions in `.agents/rules/`. Claude Code doesn't read `.agents/`, so `.claude/skills`, `.claude/agents`, and `.claude/rules` are symbolic links to the same-named folders under `../.agents/`. A conventions file is loaded when working on files matching the `paths` at its top
- Things specific to Claude Code (`settings.json`, hooks, `launch.json`) go in `.claude/`
