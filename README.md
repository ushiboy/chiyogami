# chiyogami

A 2D graphics editor for retro-style game assets (sprites, tilesets, animations, backgrounds and tilemaps), designed for people and external AI agents.

The browser app has a page to manage the project, its images, their tiles and its maps, and a page to edit one image or one map. A project holds several images, each with a palette of its own. You can draw, edit layers and selections, add and play animation frames, undo and redo, check a frame against the colors of an old console, import and export PNGs, export sprite sheets and maps as ZIPs, and save projects as JSON. The latest project is autosaved in the browser, and tabs can edit different images and maps of it at once. The [UI design](docs/ui-design.md) (Japanese) describes the pages, shortcuts and file actions.

The MCP server (stdio, or resident over HTTP) creates, opens, edits, previews and saves projects, and exports sprite sheets and maps. The page lets agents read, preview and check the open project through WebMCP or the server, and edit it together with you through the server. The command-line tool validates projects, checks an image against the colors of an old console, applies patches, and exports PNGs, sprite sheets and maps.

## Try it

Open the [Demo Site](https://ushiboy.github.io/chiyogami/) in a desktop browser. Your project stays in your browser and nothing guarantees that it is kept there, so save what matters to a file with Project → Download.

Until version 1.0, a new version may bring incompatible changes, to the project file format among others. Project files use format version 5, and files from earlier versions cannot be opened.

## Install the command-line tool and the MCP server

The [releases](https://github.com/ushiboy/chiyogami/releases) have static binaries for Linux on `x86_64` and `aarch64`. Download the `.tar.gz` for your machine and `SHA256SUMS` into an empty directory, then check and unpack it there:

```bash
sha256sum --ignore-missing -c SHA256SUMS &&
  tar -xzf chiyogami-v*-linux-musl.tar.gz
```

The unpacked directory holds `chiyogami` (the command-line tool), `chiyogami-mcp` (the MCP server), `LICENSE`, `THIRD_PARTY_LICENSES.txt` and this `README.md`. Put the two commands where you like, for example in a directory on your `PATH`. For other systems, [build them from source](#commands).

## Use it with an AI agent

Register `chiyogami-mcp` with your MCP client. With Claude Code or Codex CLI:

```bash
claude mcp add chiyogami -- /path/to/chiyogami-mcp --dir /path/to/projects --allow-origin https://ushiboy.github.io
codex mcp add chiyogami -- /path/to/chiyogami-mcp --dir /path/to/projects --allow-origin https://ushiboy.github.io
```

- `--dir` is the one directory where the server opens and saves `.chiyogami.json` files and exports sprite sheets (`export_sheet`) and maps (`export_map`). Without it, projects stay in memory
- `--allow-origin` lets pages of one more origin connect to the server, here the demo site. It takes an origin, so leave out the path `/chiyogami/`. Without it, only pages at `http://localhost:<port>` and `http://127.0.0.1:<port>` connect, over HTTP and not HTTPS

Started this way, the server and its connection to the page end with the client. To keep both across sessions and agents, run one resident server yourself and let every client connect to it. Make its secret token once, in a file only you can read:

```bash
(umask 077; openssl rand -hex 32 > ~/.chiyogami-mcp-token)
```

Then start the server with that token:

```bash
export CHIYOGAMI_MCP_TOKEN=$(cat ~/.chiyogami-mcp-token)
chiyogami-mcp --http 8787 --dir /path/to/projects --allow-origin https://ushiboy.github.io
```

Run the same `export` in the shell that starts your MCP client. If you registered the server with `claude mcp add` as above, run `claude mcp remove chiyogami` first, because that registration takes precedence over the one in `.mcp.json`.

The server listens only on `127.0.0.1` and refuses clients that do not send the token. [AI integration](docs/ai-integration.md#常駐するhttpのサーバー) shows how to register it with Claude Code and Codex CLI.

To work with the agent on the project open in the page, ask it to call `connect_browser`, choose Connect… in the page's MCP menu, paste the code it returns, and press Connect. The agent can then read and edit what you can edit on that page, you see each edit at once, and undo takes back its edits like your own. It can also save the project on the page to a file in the `--dir` directory, export its sheets and maps, and, from the page with the list of images and maps, open or create another project in its place; it asks before losing changes that were not saved to a file. Only deleting images and maps is refused until you choose Disconnect. See [AI integration](docs/ai-integration.md) for the tools and the details.

The demo site is updated with each release, and connects only to a server that speaks the same version of their protocol. If it does not connect, update `chiyogami-mcp` first. The browser may also ask whether the site may reach your local network; allow it.

## Use the command-line tool

`chiyogami` prints one line of JSON and refuses to replace a file without `--force`. See [the CLI contract](docs/ai-integration.md#clireq-015) for the patch format and exit codes.

```bash
chiyogami validate hero.chiyogami.json
chiyogami check hero.chiyogami.json --console nes
chiyogami apply hero.chiyogami.json --patch patch.json --output edited.chiyogami.json
chiyogami export edited.chiyogami.json --output hero.png
chiyogami export-sheet edited.chiyogami.json --columns 4 --output walk.png
chiyogami export-sheet game.chiyogami.json --image 5b0c1f0e-3f0a-4c59-9b1e-0d6c1a7f2e44 --output enemy.png
chiyogami export-map game.chiyogami.json --output town.tmj
```

`check` lists the colors of an image that a Game Boy, Game Boy Color, NES or SNES (`game_boy`, `game_boy_color`, `nes`, `snes`) does not have and the 8×8 pixel tiles with too many colors. It is a simple check, not a promise that the image works on real hardware.

`export-sheet` puts all frames of an image in one PNG and writes their coordinates, durations and ranges beside it (`walk.json`), in the array form of Aseprite. `export-map` writes a map in the JSON form of Tiled, and beside it PNGs of the whole map and of its tiles (`town.png`, `town-tiles-1.png`).

`validate` lists the images and the maps with the IDs that `--image`, `--frame` and `--map` take; each is optional while there is only one to choose.

## Development

The requirements and the design are in [docs/](docs/README.md) (Japanese). [AGENTS.md](AGENTS.md) is how to work on the code, for people and agents alike.

### Layout

```text
crates/editor-core   editing model and rules, independent of any environment
crates/editor-wasm   WebAssembly bindings for the browser
crates/editor-mcp    MCP server (the chiyogami-mcp command)
crates/editor-files  reading and safe saving of project files, and saving of sprite sheets and maps
crates/editor-cli    command-line tool (the chiyogami command)
apps/web             React web app
docs/                requirements and design
licenses/            licenses of the third-party software in the builds, and their generator
```

### Setup

[mise](https://mise.jdx.dev/) installs Node, pnpm and wasm-pack from `mise.toml`. rustup installs Rust from `rust-toolchain.toml`.

```bash
mise install
rustup toolchain install
pnpm install
```

### Commands

| Command         | What it does                                                                           |
| --------------- | -------------------------------------------------------------------------------------- |
| `pnpm dev`      | Build the wasm and start the web app's dev server                                      |
| `pnpm build`    | Build the wasm and the web app into `apps/web/dist` (`--base` sets the path to serve)  |
| `pnpm test`     | Run the Rust tests and the web app's tests (`test:rust`, `test:web`)                   |
| `pnpm test:e2e` | Build the MCP server and run the Chromium tests against the existing static build      |
| `pnpm fmt`      | Format with rustfmt and oxfmt (`fmt:check` only checks)                                |
| `pnpm lint`     | clippy (also for `wasm32-unknown-unknown`), oxlint and `tsc` (`lint:rust`, `lint:web`) |

`pnpm build:wasm` builds `crates/editor-wasm` with wasm-pack into the generated directory `apps/web/src/wasm`. The `dev`, `build`, `test:web` and `lint:web` scripts run it first.

`cargo build -p editor-cli -p editor-mcp` builds the command-line tool and the MCP server as `target/debug/chiyogami` and `target/debug/chiyogami-mcp`.

For end-to-end tests, install Chromium once with `pnpm --filter web exec playwright install --only-shell chromium`. Run `pnpm build --base /some/path/` after source changes, then `pnpm test:e2e`. Playwright serves the existing build under that path on port 4173.

CI (`.github/workflows/check.yml`) runs `fmt:check`, `lint`, `test:rust`, `test:web`, `build` and `test:e2e` on pushes to `main`. On pull requests it always runs `fmt:check`, and of the others only those the changed files need ([docs/testing.md](docs/testing.md#ci) has the table). `.github/workflows/pages.yml` builds the web app with `--base /chiyogami/` and deploys it to GitHub Pages when a release is published or the workflow is started by hand. When a `v*` tag is pushed, `.github/workflows/release.yml` checks that the tag is `v` and the version of every package, runs the checks and the tests, builds the command-line tool and the MCP server for Linux (x86_64 and aarch64, static), and makes a draft release of them for you to publish, which then deploys the web app. After changing a workflow or an action in `.github/actions`, run `gh actions-lock` (the [gh-actions-lock](https://github.com/github/gh-actions-lock) extension) to update the pins in `.github/workflows/actions.lock`.

### Hosting the web app

Serve the files in `apps/web/dist` from a static host. No backend is required. The path they are served from is fixed at build time: `/` by default, or for example `pnpm build --base /chiyogami/`. It must start with `/`; a relative path or a full URL does not work, and a build served from another path does not load.

To open the URL of a page directly, the host must return `404.html` for missing files, as GitHub Pages does. It sends the browser to `index.html`, which restores the URL. Use it only for paths inside the deployment path: where that path has no `index.html`, the redirect never ends. Both files contain an inline script, so a Content Security Policy must allow their hashes.

## License

[MIT](LICENSE)

The build of the web app includes the licenses of its third-party software as `THIRD_PARTY_LICENSES.txt`. `node licenses/thirdParty.ts binaries` prints those of the command-line tool and the MCP server, for x86_64 Linux unless another target follows. Both are collected from the packages themselves and fail if one has no license file; the texts that no package carries are kept in `licenses/`.
