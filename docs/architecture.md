# アーキテクチャ

```mermaid
flowchart TD
 UI[React UI] --> Session[Browser session adapter]
 WM[WebMCP] --> Session
 Bridge[chiyogami-mcp bridge (WebSocket)] --> Session
 Session --> WASM[editor-wasm]
 WASM --> Core[editor-core]
 CLI[editor-cli] --> Core
 MCP[editor-mcp independent mode] --> Core
 Session --> IDB[IndexedDB]
```

図のCoreは共通ソースを示す。ブラウザとネイティブでメモリを共有しない。リアルタイムモードではブラウザの既存セッションに操作を転送し、ネイティブ側で別の編集状態を持たない。

## リポジトリ案
```text
Cargo.toml
pnpm-workspace.yaml
crates/
  editor-core/
  editor-wasm/
  editor-mcp/
  editor-cli/
apps/web/
  src/components/
  src/editor/
  src/webmcp/
docs/
```

| モジュール | 責務 |
|---|---|
| core | モデル、編集コマンド、検証、履歴、レンダリング用RGBA、形式変換 |
| wasm | wasm-bindgen、型変換、エラー変換 |
| mcp | ツール定義、stdio、独立編集、任意のセッション転送 |
| cli | ファイル操作、一括変換、検証 |
| web | React、Canvas 2D、入力、IndexedDB、WebMCP登録 |

coreはDOM、OSファイルI/O、ネットワーク、MCPに依存しない。I/Oはアダプターで行う。Reactは編集データを二重管理せず、revisionと表示用スナップショットを購読する。Canvasは最近傍拡大を使用する。Wasm境界は領域単位のバッファ転送を基本とする。

採用済み：wasm-bindgen 0.2.130、wasm-pack 0.15.1（`--target web`、出力は `apps/web/src/wasm`、コミットしない）。webは生成されたESモジュールを `apps/web/src/editor/core.ts` から初期化して呼び、Viteにwasm用プラグインは追加しない。ビルド結果のwasmは静的アセットとして配信される。

serde（MCPの引数とcoreのJSON v1）、serde_json（JSONの読み書き）、png 0.18.1（coreのPNG書き出し）、base64 0.23.1（MCPの画像コンテンツ）。webのTypeScriptは `Uint8Array.prototype.toBase64` を使うため lib を ES2026 にしている。`toBase64` はページのツール（WebMCPとブリッジ）の中だけで使っており、対応ブラウザの下限は未決のまま（`docs/decisions.md`）。Vite、pnpm、Vitestはリポジトリ作成時から使用。WebMCPの型は webmcp-types 0.2.1。テストでは @w3c/webmcp-polyfill 0.2.2 を jsdom 上で使う（本番には含めない。happy-dom はポリフィルが前提とする `Document.prototype.defaultView` がないため使えない）。MCPはrmcp 3.16.0（既定featureを外し `macros`・`server`・`transport-io` のみ。chronoはRUSTSEC-2026-0543のため入れない）とtokioのシングルスレッドランタイム。テストはrmcpのクライアント（`client`・`transport-child-process`）でビルド済みバイナリを子プロセスとして起動する。ブリッジはtokio-tungstenite 0.30.0（WebSocket）、futures-util 0.3.34、getrandom 0.4.4（トークン）。webのブリッジのテストは ws 8 を偽のchiyogami-mcpとしてnode環境で使い、画面のテストは @testing-library/react 16 を使う（jsdom 31 のWebSocketは内部のundiciとjsdomのEventが合わず動かないため、画面のテストでは接続をモックする）。

候補技術：serde-wasm-bindgen、image（PNG入力 REQ-024 用。書き出しは png に決定）、clap、Playwright。バージョンは着手時に互換性を確認して固定する。
