# 開発ロードマップ

## P0 技術検証
Rust→Wasm→Canvasの最小描画、WebMCPの機能検出・登録、通常MCPのstdio接続、既存ブラウザへの転送方式、画像プレビューを検証する。WebMCP非対応時の代替経路を確認。終了条件：検証結果と未解決事項を記録。未解決事項：公開サイトのOriginからのブリッジ接続（P2以降で確認）、ブラウザのエージェントからWebMCPのツールを呼ぶこと、AIが見るための画像の整数倍率、対応ブラウザの下限、性能（未測定）。検証コードは使い捨てにせず、本体の骨格としてTDDで残す。P0のテストは特定のREQに属さないため、テスト名にREQを入れない。

| 検証項目 | 結果 |
|---|---|
| Rust→Wasm→Canvas | 済（2026-12-20）。coreの `cel_to_rgba` をwasm経由で呼び、8×8スプライトを最近傍拡大でCanvasに描画。devサーバーと静的ビルド（`vite preview`）の両方で確認 |
| WebMCPの機能検出・登録 | 済（2026-12-20）。`apps/web/src/webmcp/tools.ts` が `document.modelContext` を検出し、MCPと同じ検証用ツール（当時は `render_cel`、現在は `preview_cel`）を登録（解除は `AbortSignal`）。Chrome 159（`about:flags#enable-webmcp-testing`）で、ネイティブの `document.modelContext`（`registerTool`・`getTools`・`executeTool`）があり `window.toolManager`・`navigator.modelContext` はないこと、登録・発見・実行がMCPと同じ結果を返すことを確認。ツールが投げたエラーの内容は呼び出し側に届かず、一律に `OperationError: Tool execution failed.` になる。ブラウザのエージェントからの実呼び出しは未確認 |
| 通常MCPのstdio接続 | 済（2026-12-20）。`editor-mcp`（バイナリ `chiyogami-mcp`、MCPの `serverInfo.name` は `chiyogami`）が検証用ツール `render_cel`（coreの `cel_to_rgba` をJSON配列で返す。画像プレビューの検証で `preview_cel` に置き換え）を1つ公開。rmcpクライアントでの統合テストで初期化・列挙・呼び出し・ツールエラーを確認。Codex CLI 0.179.0（`codex exec`、設定は `-c` で一時指定）で起動・接続・ツール発見まで確認し、呼び出しは非対話モードの承認要求で取り消された。Claude Code 2.1.353 は `.mcp.json` のサーバー承認待ちで止まった。その後（2026-12-21）、利用者が登録したchiyogami-mcpを対話モードのClaude CodeとCodex CLIから呼び、`preview_cel` の実行を確認 |
| WebMCP非対応時の代替経路 | 済（2026-12-21）。WebMCPのないブラウザ（Chrome 156相当、フラグなし）で登録を飛ばし、描画が従来どおり動きエラーも出ないことを確認。外部AIをつなぐ代替経路は、下の既存ブラウザへの転送（chiyogami-mcp経由）で用意した。WebMCPのないブラウザ（アプリ内ブラウザ）でも転送が動くことを確認 |
| 既存ブラウザへの転送方式 | 一部（2026-12-21）。chiyogami-mcpに内蔵したループバックのWebSocketへページから接続し、つながっている間は同じ名前のツール呼び出しをページへ転送する（仕組みは `docs/ai-integration.md`）。統合テスト、実バイナリとアプリ内ブラウザ、Codex CLIとClaude CodeからChromeで開いたページ経由で、実行・画像の返却・ページ側のエラーの返却・切断後にネイティブへ戻ることを確認。接続後にツールを足す最初の方式は、Codex CLIがツール一覧の変更通知に応じないため捨てた。公開サイト（GitHub Pages）のOriginからの接続は未確認で、想定する手順を `docs/ai-integration.md` に残した |
| 画像プレビュー | 済（2026-12-20）。`preview_cel` がcoreの `cel_to_png` のPNGを返す。MCPは画像コンテンツとして返すことを統合テストと実バイナリで確認（8×8スプライトのPNGを目視）。WebMCPはChrome 159で `{ type, mimeType, data }` を返し、ブラウザがPNGとして読めること、MCPとバイト単位で同じことを確認。2026-12-21に、Claude Codeが画像として受け取ること（8×8のPNG）と、Codex CLIが画像を表示することを確認。8×8のままではAIが見るには小さく、整数倍率の指定が要る |

## P1 コア基盤
REQ-001〜003,005〜007,027,030。モデル、基本描画、履歴、JSON、PNG、MITライセンス。終了条件：Rustテストで編集と入出力を確認。

## P2 基本Webエディタ
REQ-004,008〜011,024〜026。Wasm、Canvas、操作UI、レイヤー、背景、保存復元。終了条件：静的配信で人間が素材を制作・保存できる。

## P3 AI連携
REQ-012,013,015,016,028（独立編集部分）。通常MCP、WebMCP、CLI、プレビュー、バッチ。終了条件：Claude/Codexで独立編集の実接続を確認し、対応ブラウザでWebMCPを確認する。非対応時は制約を記録する。

## P4 ゲーム素材機能
REQ-017〜022。フレーム、シート、タイルセット、マップ、制約プロファイル。終了条件：キャラクターの歩行素材とタイルマップを作成し、ゲーム向けに出力できる。

## P5 共同編集・高度機能
REQ-014,023,028（共同編集部分）、任意のREQ-029。外部MCPとの既存セッション共有、オートタイル、画像処理。終了条件：人間とAIの操作が同一セッションで反映され、競合・切断・Undoが機能する。

日程は未設定。P0の検証結果によって順序を調整する。P3の独立MCPをWebMCPの成熟待ちで止めない。
