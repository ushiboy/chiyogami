# chiyogami

A 2D graphics editor for retro-style game assets (sprites, tilesets, animations, backgrounds and tilemaps), designed for people and external AI agents.

The [Rust core (P1)](docs/roadmap.md#p1-コア基盤) is complete, and the [web editor (P2)](docs/roadmap.md#p2-基本webエディタ) is implemented and under review. In the browser you can draw with a shared palette, edit layers and selections, undo and redo, import and export PNGs, and save projects as JSON. The latest project is autosaved in the browser. The [UI design](docs/ui-design.md) (Japanese) describes the screen, shortcuts and file actions.

The MCP server (stdio) and the page (WebMCP) offer PNG previews. Editing through them and the CLI are planned for P3.

The requirements and the design are in [docs/](docs/README.md) (Japanese). [AGENTS.md](AGENTS.md) is how to work on the code, for people and agents alike.

## Layout

```text
crates/editor-core   editing model and rules, independent of any environment
crates/editor-wasm   WebAssembly bindings for the browser
crates/editor-mcp    MCP server (the chiyogami-mcp command)
crates/editor-cli    placeholder for the chiyogami command
apps/web             React web app
docs/                requirements and design
```

## Setup

[mise](https://mise.jdx.dev/) installs Node, pnpm and wasm-pack from `mise.toml`. rustup installs Rust from `rust-toolchain.toml`.

```bash
mise install
rustup toolchain install
pnpm install
```

## Commands

| Command         | What it does                                                                           |
| --------------- | -------------------------------------------------------------------------------------- |
| `pnpm dev`      | Build the wasm and start the web app's dev server                                      |
| `pnpm build`    | Build the wasm and the web app into `apps/web/dist`                                    |
| `pnpm test`     | Run the Rust tests and the web app's tests (`test:rust`, `test:web`)                   |
| `pnpm test:e2e` | Run the four Chromium tests against the existing static build                          |
| `pnpm fmt`      | Format with rustfmt and oxfmt (`fmt:check` only checks)                                |
| `pnpm lint`     | clippy (also for `wasm32-unknown-unknown`), oxlint and `tsc` (`lint:rust`, `lint:web`) |

`pnpm build:wasm` builds `crates/editor-wasm` with wasm-pack into the generated directory `apps/web/src/wasm`. The `dev`, `build`, `test:web` and `lint:web` scripts run it first.

`cargo run -p editor-mcp` starts the MCP server on stdio. To use it with an MCP client, run `cargo build -p editor-mcp` and configure the client to launch `target/debug/chiyogami-mcp`. See [AI integration](docs/ai-integration.md) for the browser connection.

For end-to-end tests, install Chromium once with `pnpm --filter web exec playwright install --only-shell chromium`. Run `pnpm build` after source changes, then `pnpm test:e2e`. Playwright starts Vite preview on port 4173 and serves the existing build under `/some/path/`. The files in `apps/web/dist` can be served from a directory on a static host. No backend is required.

CI (`.github/workflows/check.yml`) runs `fmt:check`, `lint`, `test:rust`, `test:web`, `build` and `test:e2e` on pushes to `main` and on pull requests. After changing a workflow, run `gh actions-lock` (the [gh-actions-lock](https://github.com/github/gh-actions-lock) extension) to update the pins in `.github/workflows/actions.lock`.

## License

[MIT](LICENSE)
