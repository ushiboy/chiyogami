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

図のCoreは共通ソースを示す。ブラウザとネイティブでメモリを共有しない。リアルタイムモードではブラウザの既存セッションに操作を転送し、ネイティブ側で別の編集状態を持たない。

ブラウザでは、画像の中の編集を `Workspace` が、マップの中の編集を `MapWorkspace` が、画像とマップの追加・改名・削除とプロジェクトの置き換えを画面からAutosaveを通して行う。WebMCPは開いているプロジェクトの読み取りだけを、ブリッジは読み取りと編集を公開する。chiyogami-mcpは、[接続中のファイル操作](ai-integration.md#接続中のファイル操作実装済み)のために、プロジェクトのJSONをブリッジでページとやりとりし、ファイルの読み書きだけを受け持つ。ブリッジからの編集はAutosaveの `edit` が、プロジェクトの置き換えは `replaceFromOutside` が受けて同じセッションに加え、保存と画面に伝える（[画面と自動保存への反映](ai-integration.md#画面と自動保存への反映実装済み)）。浮いた内容や描画中の仮表示がある間、coreは別の編集を `PreviewActive` で拒否する。

## リポジトリの構成
```text
Cargo.toml
pnpm-workspace.yaml
crates/
  editor-core/
  editor-wasm/
  editor-mcp/
  editor-files/     プロジェクトファイルの読み込みと保存、シートとマップの保存
  editor-cli/
apps/web/
  e2e/              PlaywrightのE2E
  src/              画面（App、ImagesPage、Files、Workspace、MapWorkspace と共通の部品）
  src/bridge/       chiyogami-mcpへの接続
  src/editor/       Wasmの読込、表示倍率と座標、自動保存
  src/wasm/         wasm-packの生成物（コミットしない）
  src/webmcp/       WebMCPのツール
docs/
```

| モジュール | 責務 |
|---|---|
| core | モデル、編集コマンド、検証、履歴、レンダリング用RGBA、形式変換 |
| wasm | wasm-bindgen、型変換、エラー変換 |
| mcp | ツール定義、stdio、独立編集、任意のセッション転送 |
| files | プロジェクトファイルの読み込み、上限の検査、プロジェクト・シート・マップの壊れにくい保存 |
| cli | 引数の解析、検証・ゲーム機のチェック・パッチ適用・PNGとシートとマップの出力、結果のJSONと終了コード |
| web | React、Canvas 2D、入力、IndexedDB、WebMCP登録 |

`editor-files` は、プロジェクトファイルの読み込みと[壊れにくい保存](file-format.md#mcpとcliの保存)、[シートとマップの保存](file-format.md#cliとmcpの書き出し)を担い、coreに依存する。cliとmcpが使う。coreはOSのファイルを扱わず、mcpとcliに同じ処理を書かないために分ける。`--dir` の中かどうかの判断と、開いているプロジェクトの保持は、mcpが担う。

coreはDOM、OSファイルI/O、ネットワークに依存せず、MCPの通信・サーバー・SDKを知らない。MCPとページが共用する[読み取りツールの定義](ai-integration.md#操作の定義は1つ)は持つ。I/Oはアダプターで行う。Reactは編集データを二重管理せず、revisionと表示用スナップショットを購読する。Canvasは最近傍拡大を使用する。Wasm境界は領域単位のバッファ転送を基本とする。

採用済み：wasm-bindgen 0.2.130、wasm-pack 0.15.1（`--target web`、出力は `apps/web/src/wasm`、コミットしない）。webは生成されたESモジュールを `apps/web/src/editor/core.ts` から初期化して呼び、Viteにwasm用プラグインは追加しない。ビルド結果のwasmは静的アセットとして配信される。

serde（MCPの引数とcoreのプロジェクトのJSON）、serde_json（JSONの読み書き）、png 0.18.1（coreのPNG入出力）、base64 0.23.1（MCPの画像コンテンツ）。webのTypeScriptは `Uint8Array` の `toBase64`・`fromHex`・`toHex` を使うため lib を ES2026 にしている。`toBase64` はページのツール（WebMCPとブリッジ）の中だけで使うが、`fromHex` と `toHex` はパレットの作成と表示に使い、起動時にも必要になる。P2の対象ブラウザは[要件](requirements.md#非機能要件)を参照。Vite、pnpm、Vitestはリポジトリ作成時から使用。WebMCPの型は webmcp-types 0.2.1。ルーティングには react-router 8.5.5（MIT、版を固定、推移的な依存は2つ）の `BrowserRouter` だけを使い、データルーターとloaderは使わない。ZIPの作成は fflate 0.8.4（MIT、推移的な依存なし、版を固定）で、使う部分は約13 KB（gzip後 約5 KB）なので遅延読込にしない。IndexedDBのテストには開発用依存の fake-indexeddb 6.2.9 を使う。テストでは @w3c/webmcp-polyfill 0.2.2 を jsdom 上で使う（本番には含めない。happy-dom はポリフィルが前提とする `Document.prototype.defaultView` がないため使えない）。MCPはrmcp 3.16.0（既定featureを外し `server`・`transport-io` のみ。chronoはRUSTSEC-2026-0543のため入れない）とtokioのシングルスレッドランタイム。テストはrmcpのクライアント（`client`・`transport-child-process`）でビルド済みバイナリを子プロセスとして起動する。cliはclap 4.6.10（既定featureを外し `std`・`derive`・`help`・`usage`・`error-context` のみ）、editor-filesはtempfile 3.27.0（既定featureなし）。ブリッジはtokio-tungstenite 0.30.0（WebSocket）、futures-util 0.3.34、getrandom 0.4.4（トークン）。webのブリッジのテストは ws 8 を偽のchiyogami-mcpとしてnode環境で使い、画面のテストは @testing-library/react 16 を使う（jsdom 31 のWebSocketは内部のundiciとjsdomのEventが合わず動かないため、画面のテストでは接続をモックする）。

### 画面のスタイル

Tailwind CSS 4.3.5（MIT、開発用依存）を公式のViteプラグイン @tailwindcss/vite 4.3.5 で組み込み、部品の見た目の違い（variants）は tailwind-variants 4.2.1（MIT、推移的な依存なし）で書く。同じ種類のクラスを重ねて渡さないので、重なりを解決する処理を含まない `tailwind-variants/lite` を使う（gzip後で約11 KB小さい）。アイコンは react-icons 5.7.0（MIT、推移的な依存なし）から Lucide（ISC、`react-icons/lu`）だけを使い、使うアイコンだけがビルドに入る。どれも版を固定する。

- 入口は `apps/web/src/main.css`。くり返し使う色と文字の大きさを `@theme` に1回だけ書き、クラス名と `app.css` の両方から使う。間隔の単位（`--spacing`）は4ピクセルに固定する。初期値のremでは、ブラウザの文字を大きくしたときに、ピクセルで書いた `app.css` と寸法がずれるため。
- `app.css` は従来のCSS。画面を作り直すときに、その部分をTailwindのクラスへ移して消す。レイヤーの外のCSSはTailwindのクラスにいつも勝つので、`app.css` は `components` レイヤーに入れ、クラスで上書きできるようにする。
- 狭い幅（950ピクセル以下）は `main.css` の variant `narrow` だけで決める。Tailwindのクラスは `narrow:`、`app.css` は `@variant narrow` で使う。
- TailwindのPreflight（ブラウザの初期スタイルの打ち消し）は読み込まない。余白と枠の初期値を前提にした `app.css` の見た目が変わるため。

## P2の実装方針（編集セッション・描画・レイヤー・パレット・ファイル操作は実装済み）

`App` が `WasmEditor` を1つ所有し、URLから管理ページ（`ImagesPage`）、画像の編集ページ（`Workspace`）、マップの編集ページ（`MapWorkspace`）のどれを出すかを決める。プロジェクト、Autosave、WebMCPの登録、ブリッジ接続はページの外にあり、移っても作り直さない。初期化が完了する前に破棄した場合は生成せず、生成後は画面破棄時にWebMCPの登録を解除して `free()` する。`App` は画像とマップの一覧（種類、ID、名前、寸法など）を持ち、Autosaveがプロジェクトか画像の変化を知らせるたびに読み直す。編集ページは、Autosaveが画像かマップを[このタブのものにしてから](file-format.md#複数のタブ)出す。開く、待つ、ないIDを知らせる、離れる処理は、画像でもマップでも同じ1本を通る。URLのIDを編集ページに渡し、移るか離れるたびに作り直す。`Workspace` と `MapWorkspace` は、一覧の項目のrevisionが手元の表示より新しければ、外からの編集か、マップならほかのタブの保存が入ったとみて表示を読み直し、選択を追う。`Workspace` はツールと選択中のコマ・層・色を持ち、描画中のポインターIDと始点をrefに置く。

矩形の座標と寸法は画面側で保持する。コピーと浮動中の画素番号は `WasmEditor` 内の別々の `Block` が所有し、移動・変形時にクリップボードを変えない。コピーは元の画像のIDと組で持ち、別の画像への貼付は `InvalidReference` で拒否する。色の追加・削除と、そのUndo・Redoのどれでも、[色が入ったか抜けた番号](editor-core.md#確定と履歴)以降の色を含むコピーは捨て、それより前の色だけのコピーは残す。番号は付け替えない。画面には浮動中の原点と寸法だけを返す。確定・取消で浮動内容を、編集ページを離れるときとエディタの解放で両方を破棄する。

編集ページを離れるときの後始末は、リンクでもブラウザの戻る・進むでも、`App` の1か所で行う。`App` が Autosave の `leave()` を呼び、その中で、浮いた内容は確定、描画中の仮表示は取消とし、続けてコピーと履歴を消す（Wasmの `leave()`）。その後で待たずに保存する。プロジェクトを解放するときは、この後始末を解放より先に行う。再生と描画の予約は編集ページの破棄で止まる。これで管理ページには仮の編集が残らず、ファイル操作が `PreviewActive` で拒否されることはない。

PNGとシートの書き出し、コマ切替は、浮いた内容を先に確定してから始め、確定に失敗したら中止する。ファイル操作は管理ページだけにある。Files は検証済みの候補を保持し、取消・画面破棄時に解放する。PNGはcoreが画像1件のプロジェクトとパレット番号の変換結果を返す。Wasmで変換内容を取得した後に候補のエディタへ所有権を移し、編集画面と同じ描画処理で見本を表示する。JSON・PNG読込には通し番号を付け、取消・破棄後に完了した読込から候補を作らない。Add to this project では、候補の画像の写しを `addFirstImageOf` で今のプロジェクトに足し、成功したら候補を解放する。断られたら候補は残るので、同じ候補を新しいプロジェクトとしても開ける。Replace で候補の所有権を Autosave に渡す。切替時に旧エディタを解放し、初回作成・置換から表示までに破棄された場合は待機中のエディタも解放する。ブリッジとWebMCP登録はプロジェクトの切替をまたいで維持する。

REQ-011では App が初期化時に[保存データ](file-format.md)を読み、編集ページがスナップショットの revision を、編集している画像かマップのIDと一緒に Autosave に通知する。Autosave がタイマー、保存状態（App が受け取って画面に出すのは[失敗だけ](ui-design.md#p2の画面)）、ページの表示・非表示・終了の通知と書込み順序を管理する。保存していないものは「描いた画像とマップと、最後に描いた順番」「一覧の変更があるか」「プロジェクトを置き換えたか」で覚え、書き終えたときに消す。書込み中に描いた分は順番が新しいので残り、次に書く。画像とマップの追加・改名・削除・置き換えも同じ順番待ちに並び、[ほかのタブの保存と合わせて](file-format.md#複数のタブ)1つのトランザクションで済ませる。タブ間の鍵は `lockItem` で取り、保存していない画像とマップの鍵は放さない。接続は操作ごとに開き、トランザクションを開始したら閉じるよう要求する。破棄時は通知を解除してタイマーを止め、遅れて届いた結果からエディタを使わない。

初期表示と確定した操作の後に、表示用のコマIDと表示時間の列、名前付き範囲、層一覧（JSON）、パレット（RGBAバイト列）、revision、Undo/Redo可否をWasmから取得する。層の指定には一覧の下からの位置を渡す。選択の追跡にはIDを使う。なくなったときに前の近いものへ移る判断は、層もコマも `followId` の1か所にあり、画面からの操作と外からの編集で共用する。パレットの番号が変わったときの選択中の色の新しい番号も、Wasmの `followColor` に聞く。1回の呼び出しで何度変わっても、最後の番号を返す。その色が残っているかは `keepsColor` が返す。色の変更・追加では各成分を数値のまま渡し、Wasm側でバイトへの変換前に検査する。

`Workspace` と `MapWorkspace` は、表示欄を `Viewport`、[ツールバー](ui-design.md#編集ページのツールバーreq-003004005008020)を `Tools`、層の欄を `Layers`、押してから離すまでの1筆を `useStroke` に任せる。画像とマップに共通の5つの道具は `Tools.tsx` の1つの表に置く。`Tools` は道具の表を受け取り、ボタン、アイコン、ショートカットを同じ表から引く。押せるかどうかも1か所で決め、ボタンとショートカットの両方が使う。画像の Selection tools も同じ形の表を `Workspace` が持つ。`useStroke` は始点、移動、確定、取消と、上限を超えた時の扱いを受け持ち、何を描き始めるかだけを編集ページから受け取る。`Viewport` は幅と高さ、位置の単位（画像は1画素、マップは1マス）を受け取り、拡大・縮小と移動、面の上の位置、ポインターの取り込みと、入力中にショートカットを止める判断を受け持つ。描く内容、道具、層は知らず、移動以外のポインター操作と拡大・縮小以外のキーを編集ページに渡す。[スクロールバー](ui-design.md#スクロールバーreq-009)も `Viewport` が表示欄の外の兄弟要素として描くので、その操作は描画に届かない。つまみの長さと位置、ドラッグ先の計算は `src/editor/viewport.ts` にまとめる。表示欄の上の[位置と倍率の帯](ui-design.md#位置と倍率の帯req-009)は `ViewportStatus` が描き、ボタンはキーと同じ拡大・縮小の処理を呼ぶ。アイコンのボタンの見た目と名前の出し方は `IconButton` にまとめ、ツールバーと帯で共用する。`Layers` は一覧、操作のボタン、層の編集のダイアログを出し、変更は編集ページがcoreに送る。断られた理由は、ボタンならページの知らせに、ダイアログならその中に出す。

`MapWorkspace` は、選んだタイルを画像とその中の矩形（列、行、幅、高さ）で持つ。タイルの番号は画面に出さず、Wasmの中で矩形から求める。タイルの一覧は `TileSheet`、絵と区切りの線は `Tiles…` の見本と同じ `TilePicture` が描く。1筆の間は `takeDirty` が返すマスだけを `mapRgba` で受け取って描き直す。Autosaveがほかのタブの保存を取り込むと、`App` が一覧を読み直して渡すので、`MapWorkspace` はマップの全体、タイルの一覧、選んだタイルの絵と、Undo・Redoの可否を新しくする。一覧の項目は読んだ時のrevisionを持ち、絵を描き直す目印になる。

ゲーム機のチェックは、`ConsoleCheck` が欄と枠を描く。右の欄は、画像とマップの編集ページで共通の `SidePanel` が上下に分け、下の切り替えは `Tabs` が受け持つ。隠した欄もReactの `Activity` で状態を残し、出し直した時に選択中の層を見える位置へ送る。選んだ機種と、右と下の欄の開閉（`Panels.tsx` の `usePanels`）は `App` が持つので、編集ページが替わっても残る。欄の ⋮ は `Menu` が項目の表から描き、項目が開くダイアログは、メニューが閉じると一緒に消えないよう、`Dialog` をメニューの外に置く。結果はWasmの `checkConsole` がcoreの検査をそのまま、[ツールの件数の上限](requirements.md#p4の受入条件と上限)なしで返す。画面は数え直さず、画像、コマ、revision、機種のどれかが替わった時だけ呼ぶ。枠は、区切りがいくつあっても1つのSVGの線にまとめる。

編集対象のコマは `Workspace` がIDで持ち、一覧から位置を引いて描画、領域編集、スポイト、合成に渡す。PNGの出力にも同じ位置を使う。浮動内容には開始時のコマと層の位置を保持する。画素のUndo・Redoは対象コマの位置を返す。縮小画には、仮表示を含まない確定済みの絵を `frameRgba` で受け取って描く。管理ページのカードと編集ページの一覧（`ImageDrawer`）は、画像もマップも同じ `ItemList` で並べ、コマ欄も含めて `useVisiblePictures` を使い、見えている分だけ描いて、外れたら画素を解放する。コマの選択は保存と履歴に含めない。

操作別の型付き入口でcoreの編集に変換する。Wasmは「今の画像」を持たず、読み取りと編集は対象の画像のIDを最初の引数で受け取る。IDの一覧は `images()` と `maps()` が返し、寸法は画像を `width`・`height`、マップを `mapSize` で読む。`addImage`・`addMap`・`setTileSize` はcoreの同名の処理を呼ぶ。名前・改名・削除・削除できるかの判定（`itemName`・`renameItem`・`deleteItem`・`checkDeletion`）と、層の一覧・改名・操作（`layers`・`rename`・`layer`）、`takeDirty` は、画像かマップのIDを受け取る。IDはプロジェクトの中で重ならないので、画面は種類で分けずに済む。マップだけの入口は、描き始める `beginOnMap` と、見えているタイルを調べる `pickTile` の2つで、`drag`・`commit`・`cancel`・`undo`・`redo` は共通。`beginOnMap` は置くタイルを画像のIDとタイル単位の矩形で受け取り、`pickTile` は `[images() の中の位置, 列, 行]`、空のマスなら空配列を返す。`mapRgba` はマス単位の範囲の絵を返す。`checkMapSize` は追加できないマップの大きさの理由を返す。`tiles` は今のタイルの指定を、`tileGrid` はその大きさで切った時の列と行を返す。`addFirstImageOf` は別の `WasmEditor` の最初の画像の写しを足す。`openWith` は保存されているプロジェクトを1回だけ検査して開き、指定した画像とマップの中身を手元のものにした、新しい `WasmEditor` を返す。`takeSaved` は同じ差し替えの結果を、新しく作らずに今の `WasmEditor` へ[取り込む](editor-core.md#複数の画像と履歴)。`checkDeletion` は消せない理由を[coreの同じ判定](editor-core.md#複数の画像と履歴)から返し、画面は確認を出す前に呼ぶ。ない画像のIDは `InvalidReference` で拒否する。コマのIDを受け取る操作（`frame`、`setDuration`、`setRange`）はそのIDで画像が決まる。始めた描画と浮動内容の続き、Undo・Redoは[対象の画像](editor-core.md#複数の画像と履歴)が決まっているので、どれも画像のIDを受け取らない。IDを毎回引く時間は[計測](testing.md#画像のidを毎回引く時間)では無視できる。領域操作の矩形は `[x, y, 幅, 高さ]` の順で渡す。入力は符号なし型やバイト配列への変換前に有限な整数と範囲を検査する。描画の開始位置は画像内に限る。`drag` は始点からの変位を符号付き32ビット整数として受ける。領域編集の浮動内容の原点にも負数を許す。編集エラーはjs-sysの `Error` の `name` に[coreの種別](editor-core.md#エラー)、`message` に表示文を入れる。数値が有限な整数でない場合や型の範囲外の場合は、Wasm側だけの種別 `InvalidNumber` を返す。画素番号はcoreに保ち、合成RGBAは変更矩形をJS所有の配列にコピーする。Wasmメモリ拡張で無効になるビューを保持しない。`takeDirty(item)` は前回取得後にその画像かマップで変わった所を囲む矩形を `[x,y,幅,高さ]`（画像は画素、マップはマス単位）で返す。変更がないか、変わったのが別の対象なら空配列を返す。初回表示は全面を転送する。

WebMCPやブリッジの接続がなくても編集できるようにする。

### 静的配信（REQ-026）

配信先のパスはビルド時に決める。既定は `/` で、別のパスは `pnpm build --base /some/path/` のように渡す。Viteの `base` を通して、JS・CSS・Wasmの参照、`404.html` の転送先、[自動保存のデータベース名](file-format.md#p2の保存req-011027)、[接続コード](ai-integration.md)の保存キーが、この1つの値から決まる。ブラウザに保存するものの名前は、どれも `apps/web/src/deploymentKey.ts` で作る。

配信先の中のファイルがないURLを開くと、次の順に元のURLへ戻る。

1. サーバーが `404.html` を404で返す。
2. `404.html` が、残りのパスとクエリを `/配信先/?/…` に詰めて転送する。中の `&` は `~and~` に置き換える。
3. サーバーが `index.html` を200で返す。先頭のスクリプトが、JSの起動より前にURLを元に戻す。

`404.html` は `%BASE_URL%` の置き換えを受けるため、`public/` ではなくViteの2つ目の入口に置く。`404.html` を返すのに配信先に `index.html` がない置き方では転送が終わらないので、`404.html` は配信先の中だけで返す。URLに元からある `~and~` は `&` に変わる。

開発用の `@playwright/test` は1.66.1に固定し、Chromiumで静的ビルドを検査する。

## P3の実装方針（実装済み）

操作の型、revisionの照合、パッチの適用、読み取り、エラーのJSONは[core](editor-core.md)に置き、mcp・cli・wasmは受け渡しだけを担う。ツールの契約は[AI連携設計](ai-integration.md)に置く。

- 操作の型からMCPの引数の定義を作る `schemars` 1.2.3は、coreの任意のfeatureとし、mcpとテストだけで有効にする。wasmには入れない。mcpは、作成・Undoなど自分のツールの引数の定義も同じ方法で作る。
- ページの読み取りツールの定義は、[coreのJSON](editor-core.md#プロジェクトの読み取りreq-016)をWasmから渡す。`schemars` で作る方式は、試作でWasmがgzip後に約37 KB増えたため採らない。読み取りを加えたWasmは377 KBから443 KB、gzip後は171 KBから195 KBになった（2026-12-26）。増加の約7割は、JSONの引数の解釈による。
- 読み取りツールは、`App` が持つ今の `WasmEditor` を呼び出し時に参照する。登録はプロジェクトの切替をまたいで維持する。参照は解放の前に外し、新しいプロジェクトが表示されるまでは、プロジェクトが要らない `get_console` のほかは `NoProject` を返すので、解放済みのエディタは使わない。
- 最大の画像（1,024×1,024、7層のノイズ）の `preview_image` は、ブリッジ経由で約0.34秒かかり、その間ページの操作が約0.31秒止まる。1つのメッセージは約4.8 MBで、ブリッジの受信の上限（1フレーム16 MiB）に収まる（2026-12-26、画面なしのChromium）。

## 再生

再生中の表示位置は編集対象と分ける。画面は `requestAnimationFrame` の時刻と描画の予約だけを扱い、[表示するコマの決定](editor-core.md#再生位置)は毎回coreに任せる。合成とCanvasへの描画は、コマが変わったときだけ行う。合成済みの画像はためない。

## P4のシートとマップの書き出し

coreは[シートの配置](file-format.md#シートの配置と座標json)を計算し、見本と出力で共用する。呼び出し側から受け取った画像名を座標JSONに入れ、PNGとJSONを返す。CLIと独立MCPは、どちらも `editor-files` で両ファイルを保存する。AI向けの[全コマの一覧](ai-integration.md#全コマの一覧)も同じ配置の計算を使う。ZIPを使うのは画面だけなので、Web側で `fflate` を使ってまとめる。

画面はWasmから、列数ごとの配置（`sheetLayout`）、並べた絵のRGBA（`sheetRgba`）、PNGとJSON（`sheetFiles`）を受け取る。数値でない列数は0としてcoreに渡し、理由を1つにそろえる。書き出しは「Exporting…」を表示する次の描画を待ってから、同じスレッドで行う。Web Workerは使わない。最も重いプロジェクトでも画面が止まるのは[約1.7秒](testing.md#画面のシートの書き出し)で、頻繁に行う操作ではないため。

マップでは、ファイル名と使っている画像のIDの組（`mapFileNames`）、名前と中身の組（`mapFiles`）を受け取り、そのままZIPに入れる。ZIPの作成とダウンロード、「Exporting…」の表示、失敗の知らせは、シートとマップで1つの `ExportForm` が担う。
