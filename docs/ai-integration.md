# AI連携設計

## 2つの編集モード
独立編集：ネイティブMCP（stdio）またはCLIがローカルのプロジェクトを開き、Rustコアで操作し、明示保存する。ブラウザとはファイルで受け渡す。

リアルタイム：WebMCPまたは任意のローカルMCPブリッジがブラウザの同一Wasmインスタンスにコマンドを送る。UIに即時反映する。外部AIのネイティブWebMCP対応は前提にしない。

P0の検証用に、ツール契約とは別に `preview_cel`（width, pixels, palette → RGBA PNG）だけを、MCPとWebMCPの両方に同じ名前・同じPNGで公開している。MCPは画像コンテンツ（base64のPNG、`image/png`）で返す。WebMCPには画像の型がないため、MCPの画像コンテンツと同じ形のオブジェクト `{ type: "image", mimeType: "image/png", data }` を返し、ブラウザがJSON文字列にする。これはP0の検証用ツールの挙動で、ツール契約ではない。WebMCPの幅は、wasmへ渡すと2^32で折り返されるため、渡す前に1〜2^32−1の整数かを確かめる。WebMCPは `document.modelContext.registerTool` で登録する（仕様ドラフトの一部の記述にある `window.toolManager` は、ポリフィル・型定義・Chrome 159のいずれにもない）。WebMCPではツールのエラー内容が呼び出し側に届かないため、エラーの理由をAIに返す方法はツール契約で決める。下記の契約が入るときに置き換える。

## ツール契約案
| ツール | 入力の概要 | 結果 |
|---|---|---|
| get_project_info | なし | ID、revision、プロファイル |
| create_image | kind,width,height,palette_id | image_id |
| get_pixels | image/frame/layer,rect | インデックス配列 |
| set_pixels | 対象ID,rect,rows,expected_revision | revision,変更範囲 |
| draw_line / draw_rect / flood_fill | 対象ID,座標,色 | 変更範囲 |
| set_palette / replace_color | 対象ID,色 | revision |
| create_layer / duplicate_frame | 対象ID,属性 | 新ID |
| create_tileset / create_map | サイズ,参照 | 新ID |
| get_tileset | tileset_id | ID一覧とプレビュー |
| set_tiles / fill_map_area | map/layer,領域,TileRef | revision |
| get_preview | 対象ID,領域,倍率 | PNG画像または対応する画像参照 |
| validate_project | なし | 診断一覧 |
| undo / redo | expected_revision | revision |
| export_asset | 対象ID,形式 | 出力情報 |

更新ツールは対象IDとexpected_revisionを要求する方針。座標は整数、色はパレット番号。rowsは文字列または数値配列の明示的な形式を定義し、幅・高さを検証する。画像プレビューは通常MCPの画像コンテンツを候補とする（P0の `preview_cel` で返せることは確認済み）。WebMCPは画像をJSON内のbase64として返せるが、ブラウザのエージェントがそれを画像として扱うかは未確認。扱わない場合はピクセル配列と別の閲覧経路を用意する。

## 共同編集
ブラウザを状態の正本とし、操作キューで直列化。revision不一致は拒否し、AIに再取得を促す。人間のドラッグ中は外部更新を待機または拒否する。セッション選択、接続表示、切断、AI操作のUndoを提供する。

ブリッジはchiyogami-mcpに内蔵する（P0で実装）。`connect_browser` が返す接続コード（`ポート-トークン`）を人がページの接続欄に貼ると、ページが `ws://127.0.0.1:ポート/トークン` へ接続する。ツール一覧は常に同じで、ページがつながっている間は `connect_browser` 以外の呼び出しを同じ名前のままページへ転送し、つながっていなければchiyogami-mcpの中で実行する。ツール一覧の変更通知に応じないクライアント（Codex CLI）があるため、接続によって一覧を変えない。ページはWebMCPと同じツール一覧（`apps/web/src/webmcp/tools.ts` の `EDITOR_TOOLS`）で実行し、MCPの内容の形の結果（画像を含む）はそのまま返す。接続コードはタブのsessionStorageに置き、再読み込み後につなぎ直す。chiyogami-mcpが終わるとコードは使えなくなる。公開サイトからの接続は未確認で、P3で検証する。次の手順を想定している：`pnpm build` の出力を静的ホスティング（GitHub Pagesなど）に置く、MCPクライアントにchiyogami-mcpを `--allow-origin https://<ユーザー名>.github.io` 付きで登録する、公開ページに接続コードを貼る。httpsのページから `ws://127.0.0.1` への接続は、ループバックを安全とみなす例外で混在コンテンツにならない見込みだが、Chromeでは公開サイトからループバックへの接続にローカルネットワークアクセスの許可が求められる見込みで、許可後につながるかとSafariの扱いを確かめる。別ブラウザを起動するだけでは共同編集を満たさない。WebMCPが利用不能でも通常の編集と独立MCPは動作する。

## 安全性
明示的な接続許可、セッション限定トークン、ループバック限定（ローカルブリッジの場合）、Origin検証、操作上限、切断機能を設ける。P0では、接続コードを貼る操作（接続許可）、chiyogami-mcpの起動ごとのトークン、127.0.0.1での待ち受け、Origin検証（ループバックのhttpと `--allow-origin` で渡したもの）、ページの切断ボタンを実装した。操作上限は未。ファイル操作は許可された作業ディレクトリ内に限定し、上書きは明示指定。任意コード実行ツールは公開しない。

## CLI案
`chiyogami validate project.json` / `chiyogami export project.json --asset ID --format png --output out.png` / `chiyogami apply project.json --commands patch.json --output updated.json`。終了コード0は成功、非0は失敗。機械可読出力と診断を分離する。
