# テスト戦略

| 層 | 手段 | 主な対象 |
|---|---|---|
| Rust単体 | cargo test | REQ-001〜007,022,027：描画、履歴、制約、形式 |
| Rust統合 | cargo test | REQ-017〜021：フレーム、タイル参照、マップ |
| Wasm | Vitest（実際のwasmビルドを読み込む） | REQ-008：ネイティブとWasmの同一入力結果 |
| UI | Vitest（DOMが要るものはjsdomと@testing-library/react、WebMCPはポリフィル、ブリッジの通信はnode環境でwsの偽サーバー） | REQ-009,010,024,025：座標変換、操作、状態通知 |
| E2E | Playwright | REQ-008〜011,026：描画、保存復元、静的配信 |
| MCP/CLI | プロトコル統合テスト（`crates/editor-mcp/tests`：rmcpクライアントがバイナリをstdioで起動） | REQ-012〜016,028：ツール契約、競合、エラー |
| VRT | Playwright | Canvas・タイムライン・マップの代表画面 |

## 重要ケース
- 塗りつぶし境界、透明色、範囲外座標、空領域。
- バッチの途中失敗、Undo/Redo、Redo分岐、ロックされたレイヤー。
- JSON往復、旧版移行、不正参照、巨大入力、PNGデコード上限。
- タイル参照中の削除、タイルセット編集後のマップ更新。
- 人間の編集とAI更新の競合、切断・再接続、別セッションへの誤接続拒否。
- WebMCP非対応環境で通常機能が利用可能。

## CI
実装済み（`.github/workflows/check.yml`）：rustfmt・oxfmtの整形確認、clippy（`wasm32-unknown-unknown`向けのcore・wasmを含む）・oxlint・tscの検査、Rustとwebのテスト、webのビルド。使用するActionsは `gh actions-lock` でSHAを固定し、`verify-lockfile.yml` で検証する。依存の更新はdependabot（7日のクールダウン）。

Wasmビルドは `pnpm build:wasm` を `test:web`・`lint:web`・`build` が先に実行するため、CIでも同じ経路で行われる。今後追加する案：Playwright E2E。VRTは固定ブラウザ・フォント・画面サイズで実行し差分画像を保存する。

性能計測：32×32スプライト、256×256背景、128×128タイルマップを代表ワークロードとし、描画・バッチ・Undo・Wasm転送・再描画の時間とメモリを記録する。数値目標は実測後に決定。Claude/Codexとの実接続は自動テストだけで代替せず、バージョンと結果を記録する。
