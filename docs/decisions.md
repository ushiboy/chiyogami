# 設計判断と未決事項

## 確定事項（ユーザー指定）
- マップエディタを含む5種類の素材制作。
- コンソール制約はプロファイル選択方式。
- 独立編集とリアルタイム共同編集の両方。
- AIチャットは外部エージェントのみ。
- 完全なサーバーレスSPA、OSS（MIT）。
- 開発資料は用途別Markdown。
- プロジェクト名・リポジトリ名は chiyogami。
- P0の検証コードは本体の骨格として残す。
- Wasmのビルドは wasm-pack `--target web`。
- 利用者に見える名前はプロジェクト名に揃える：CLIは `chiyogami`、MCPサーバーはバイナリ `chiyogami-mcp`、`serverInfo.name` は `chiyogami`。crate名は `editor-*` のまま。
- P0のMCP検証は接続確認のみとし、ツール契約は決めない（検証用ツールは1つ。画像プレビューの検証で `render_cel` を `preview_cel` に置き換えた）。
- PNGの書き出しはcoreで png クレートを使う。
- P0の検証用ツールのWebMCPの返り値は、MCPの画像コンテンツと同じ形 `{ type, mimeType, data }` とする（P0の挙動であり、ツール契約ではない）。
- ローカルブリッジはchiyogami-mcpに内蔵したループバックのWebSocketとし、認証は人が貼る接続コードとOrigin検証とする。ツール一覧は固定し、転送先だけを切り替える（ツール一覧の変更通知に応じないクライアントがあるため）。仕組みは `docs/ai-integration.md`。
- 開発環境：Rust 1.100.1、Node 26.15.1、pnpm 12.30.1（`rust-toolchain.toml`、`mise.toml`）。TypeScriptの整形・静的解析は oxfmt・oxlint。

## これまでの議論に基づく設計方針
Pure Rustコア、Wasm、React/TypeScript、Canvas 2D、通常MCP・WebMCP・CLI、インデックスカラー、IndexedDBとJSON保存。静的SPAと任意のローカルブリッジを分離する。

## 本資料で追加した設計案（承認・検証対象）
透明インデックス0、単一画像パレットから開始、安定ID、revisionによる楽観的競合制御、バッチ原子性、行優先データ、初期RGBA PNG、固定セルシート（初期RGBA PNGはP0で `cel_to_png` として実装済み、承認待ち）、UI配置、フェーズ順序。NPC等のゲームロジックは対象外、衝突情報は保留。

## 未決事項
| 項目 | 判断時期 |
|---|---|
| WebMCP API・対応ブラウザ・Claude/Codex互換性（API面はP0でChrome 159の `document.modelContext` を確認済み。Claude Code・Codex CLIからはchiyogami-mcp経由（stdioとブリッジ）で呼べることを確認済み。ブラウザのエージェントからWebMCPを直接呼ぶことと他ブラウザは未） | P0/P2 |
| パレットバンク・透明色の厳密な実機制約 | P4 |
| 最大画像/マップサイズ・履歴容量・性能目標 | P1 |
| 正式JSONスキーマと拡張子 | P1 |
| UIデザイン・ショートカット | P2 |
| マップJSON互換性・オートタイル規則 | P4/P5 |
| 依存ライブラリのバージョン | 各フェーズ着手時 |

性能測定は未実施（P1で行う）。実装と外部AI接続検証はP0で実施した（結果と残りはroadmap）。WebMCPの仕様やブリッジの動作は最新の公式資料とPoCで確認する。未検証のAPIを確定仕様として扱わない。
