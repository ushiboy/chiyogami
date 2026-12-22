# chiyogami

A 2D graphics editor for retro-style game assets (sprites, tilesets, animations, backgrounds and tilemaps), for people and for external AI agents. The Rust core holds the editing rules. Work on the core foundation (P1) is underway. Rust callers can create indexed images, draw points, lines and rectangle outlines, flood-fill regions, save and load projects as JSON, and export images as PNG. Each batch of edits can be undone or redone as a unit while it remains in history. The static web app draws a sample sprite through WebAssembly, and the MCP server (stdio) and the page (WebMCP) each offer a PNG preview tool. The CLI is planned for P3.

The requirements and the design are in [docs/](docs/README.md) (Japanese). [AGENTS.md](AGENTS.md) is how to work on the code, for people and agents alike.

## Layout

```text
crates/editor-core   editing model and rules, independent of any environment
crates/editor-wasm   WebAssembly bindings for the browser
crates/editor-mcp    MCP server (the chiyogami-mcp command)
crates/editor-cli    command-line tool (the chiyogami command)
apps/web             React web app
docs/                requirements and design
```

## Setup

[mise](https://mise.jdx.dev/) installs Node, pnpm and wasm-pack from `mise.toml`; rustup installs Rust from `rust-toolchain.toml`.

```bash
mise install
rustup toolchain install
pnpm install
```

## Commands

| Command      | What it does                                                                           |
| ------------ | -------------------------------------------------------------------------------------- |
| `pnpm dev`   | Build the wasm and start the web app's dev server                                      |
| `pnpm build` | Build the wasm and the web app into `apps/web/dist`                                    |
| `pnpm test`  | Run the Rust tests and the web app's tests (`test:rust`, `test:web`)                   |
| `pnpm fmt`   | Format with rustfmt and oxfmt (`fmt:check` only checks)                                |
| `pnpm lint`  | clippy (also for `wasm32-unknown-unknown`), oxlint and `tsc` (`lint:rust`, `lint:web`) |

`pnpm build:wasm` builds `crates/editor-wasm` with wasm-pack into `apps/web/src/wasm` (not committed); `dev`, `build`, `test:web` and `lint:web` run it first. `cargo run -p editor-mcp` starts the MCP server on stdio; an MCP client launches the built `target/debug/chiyogami-mcp` as its command. To let a published page connect to it, pass that page's origin with `--allow-origin <origin>`; loopback `http` origins are always allowed.

CI (`.github/workflows/check.yml`) runs `fmt:check`, `lint`, `test` and `build` on pushes to `main` and on pull requests. The actions it uses are pinned in `.github/workflows/actions.lock`; after changing a workflow, run `gh actions-lock` (the [gh-actions-lock](https://github.com/github/gh-actions-lock) extension) to update it.

## License

[MIT](LICENSE)
