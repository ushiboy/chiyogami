# アーキテクチャ

```mermaid
flowchart TD
 UI[React UI] --> Session[Browser session adapter]
 WM[WebMCP] --> Session
 Bridge["chiyogami-mcp bridge (WebSocket)"] --> Session
 Session --> WASM[editor-wasm]
 WASM --> Core[editor-core]
 CLI[editor-cli] --> Core
 CLI --> Files[editor-files]
 MCP --> Files
 MCP[editor-mcp independent mode] --> Core
 Files --> Core
 Session --> IDB[IndexedDB]
```

図のCoreは共通ソースを示す。ブラウザとネイティブでメモリを共有しない。ページとつないだときは、ブラウザの既存セッションに操作を転送し、ネイティブ側で同じプロジェクトの編集状態を別に持たない。

## 責務と依存方向

| モジュール | 責務 |
|---|---|
| `crates/editor-core` | モデル、編集の規則、検証、履歴、合成、形式変換。DOM、OSのファイル、ネットワークと、MCPの通信・SDKを知らない |
| `crates/editor-wasm` | coreとブラウザの境界。型とエラーの変換だけを行う |
| `crates/editor-files` | プロジェクトファイルの読み込みと[壊れにくい保存](file-format.md#mcpとcliの保存)、[シートとマップの保存](file-format.md#cliとmcpの書き出し)。CLIとMCPに同じ処理を書かないために分ける |
| `crates/editor-mcp` | MCPサーバー（stdioと、[常駐するHTTP](ai-integration.md#常駐するhttpのサーバー)）、開いているプロジェクトの保持、`--dir` の検査、ブリッジ |
| `crates/editor-cli` | 引数の解析、結果のJSONと終了コード |
| `apps/web` | React、Canvas 2D、入力、自動保存（`src/editor`）、ブリッジ接続（`src/bridge`）、WebMCP登録（`src/webmcp`） |

- 編集の規則はcoreだけに置く。画面・MCP・CLIは受け渡しだけを行い、断る理由の文もcoreのものを使う。
- Reactは編集データを二重に持たず、revisionと表示用の写しを読む。画面の描画は、変わった矩形だけをWasmから受け取る。
- プロジェクト、自動保存、WebMCPの登録、ブリッジ接続はページの外にあり、ページを移っても作り直さない。編集ページを離れるときの後始末（浮いた内容の確定、途中の線の取消、履歴の消去、保存）は1か所で行うので、管理ページに仮の編集は残らない。
- 外からの編集は、自動保存と同じ順番待ちを通って同じセッションに入る（[画面と自動保存への反映](ai-integration.md#画面と自動保存への反映)）。

## 技術の選択

依存の版は `Cargo.toml` と `package.json` を正とする。ここには、コードから分からない選択の理由だけを書く。

- ページの読み取りツールの定義は、coreのJSONをWasmから渡す。`schemars` で型から作る方式は、Wasmがgzip後に約37 KB増えたため、MCPとテストだけで使う。
- 書き出しに Web Worker は使わない。最も重いプロジェクトでは、画面がシートで約1.8秒、マップで最大約4.6秒[止まる](testing.md#シートの大きさ2026-12-26)が、頻繁に行う操作ではないため。
- ルーティングは react-router の `BrowserRouter` だけを使い、データルーターとloaderは使わない。
- rmcpは必要なfeatureだけを有効にする。chronoは脆弱性の報告（RUSTSEC-2026-0543）があるため入れない。
- MCPのHTTPは、rmcpのStreamable HTTPの部品をaxumで待ち受ける。axumも必要なfeature（HTTP/1とtokio）だけにする。トークンの照合には、依存のないsubtleを使う。自前の比較では、最適化で比べる時間が内容によって変わらないと言い切れないため。
- 画面のテストは jsdom を使う。happy-dom は、WebMCPのポリフィルが前提とする `Document.prototype.defaultView` がなく使えない。jsdomのWebSocketは動かないので、ブリッジの通信だけはnode環境で試す。

### 画面のスタイル

Tailwind CSS で書き、部品の見た目の違い（variants）は tailwind-variants で書く。アイコンは react-icons の Lucide だけを使う。

- くり返し使う色と文字の大きさは `apps/web/src/main.css` の `@theme` に1回だけ書く。間隔の単位は4ピクセルに固定する。初期値のremでは、ブラウザの文字を大きくしたときに、ピクセルで書いた `app.css` と寸法がずれるため。
- `app.css` は従来のCSS。画面を作り直すときに、その部分をTailwindのクラスへ移して消す。クラスで上書きできるよう `components` レイヤーに入れる。
- 狭い幅（950ピクセル以下）は `main.css` の variant `narrow` だけで決める。
- TailwindのPreflightは読み込まない。余白と枠の初期値を前提にした `app.css` の見た目が変わるため。

## 静的配信（REQ-026）

配信先のパスはビルド時に決める。既定は `/` で、別のパスは `pnpm build --base /some/path/` のように渡す。JS・CSS・Wasmの参照、`404.html` の転送先、[自動保存のデータベース名](file-format.md#自動保存req-011027)、[接続コード](ai-integration.md#ブリッジ)の保存キーが、この1つの値から決まる。

配信先の中のファイルがないURLを開くと、次の順に元のURLへ戻る。

1. サーバーが `404.html` を404で返す。
2. `404.html` が、残りのパスとクエリを `/配信先/?/…` に詰めて転送する。中の `&` は `~and~` に置き換える。
3. サーバーが `index.html` を200で返す。先頭のスクリプトが、JSの起動より前にURLを元に戻す。

`404.html` を返すのに配信先に `index.html` がない置き方では転送が終わらないので、`404.html` は配信先の中だけで返す。URLに元からある `~and~` は `&` に変わる。

GitHub Pagesには `/chiyogami/` を配信先として、リリースの公開か手動の実行で配信する。mainへのpushとタグのpushでは配信しない。ページとchiyogami-mcpは[ブリッジ](ai-integration.md#ブリッジ)の版が同じでないとつながらないので、配布したchiyogami-mcpと版をそろえるため。

第三者のソフトウェアのライセンスは、Viteのビルドが `THIRD_PARTY_LICENSES.txt` として配信物に入れる。生成は `licenses/thirdParty.ts` が受け持ち、CLIとchiyogami-mcpの分も同じ仕組みで出せる。リンクするcrateとwebの `dependencies` から集めるので、CSSだけを配信物に入れるTailwind CSSも `dependencies` に置く。
