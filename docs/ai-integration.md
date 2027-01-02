# AI連携設計

CLI、MCP、WebMCPの契約と、ページとの共同編集の動きを書く。受入条件と上限の値は[要件](requirements.md#p3の受入条件と上限)に、選んだ理由は[決定事項](decisions.md#p3の決定事項)にある。

## 2つの編集モード

独立編集：chiyogami-mcp（stdio、または[常駐するHTTPのサーバー](#常駐するhttpのサーバー)）またはCLIがローカルのプロジェクトを開き、Rustコアで操作し、明示保存する。ブラウザとはファイルで受け渡す。

ページとの接続：WebMCPまたはchiyogami-mcpのブリッジで、ブラウザが開いているプロジェクトを扱う。ブリッジからは読み取りと編集ができ、編集は画面にすぐ反映される。WebMCPは読み取りだけを受け付ける。読めるのはそのページが持つプロジェクトなので、[ほかのタブ](file-format.md#複数のタブ)で編集中の画像は、管理ページでは最後に保存された内容、画像の編集ページではその画像を開いた時点の内容、マップの編集ページでは最後に保存された内容になる。外部AIがWebMCPに直接対応することは前提にしない。

### 常駐するHTTPのサーバー

chiyogami-mcpは、既定ではstdioで動く。クライアントが起動し、クライアントと一緒に終わるので、未保存のプロジェクト、履歴、ページとの接続もそこで終わる。セッションや子のエージェントごとにMCPサーバーを起動し直すクライアントでは、接続コードをそのたびに貼り直すことになる。

`--http ポート` を付けると、人が起動して止めるまで動き続け、Streamable HTTPで待ち受ける。

トークンは最初に1回だけ作り、自分だけが読めるファイルに置く。

```bash
(umask 077; openssl rand -hex 32 > ~/.chiyogami-mcp-token)
```

サーバーは、そのトークンを環境変数に入れて起動する。

```bash
export CHIYOGAMI_MCP_TOKEN=$(cat ~/.chiyogami-mcp-token)
chiyogami-mcp --http 8787 --dir /path/to/projects
```

- 127.0.0.1だけで待ち受ける。ポートに0を渡すと、空いているものを使う。つなげるようになると、標準出力に `chiyogami-mcp is ready at http://127.0.0.1:8787/mcp` の1行を、実際のポートで出す。
- 環境変数 `CHIYOGAMI_MCP_TOKEN` のトークンを必須とする。空白を含まないASCIIの文字列とし、ない、空、または使えない文字があれば起動しない。引数では受け取らず、どこにも表示しない。引数は `ps` でほかの利用者にも見えるため。
- `--dir` と `--allow-origin` の意味はstdioと同じ。`--dir` はサーバーに1つで、どのクライアントにも同じ範囲を許す。`--allow-origin` はページとのブリッジだけに効く。
- プロジェクト、履歴、ブリッジはサーバーに1組で、つないだすべてのクライアントが共有する。HTTPのセッションは作らない。同時に届いた呼び出しは順に扱い、古い[revision](#revision)の編集は拒否する。`connect_browser` だけは順番を待たず、保存などがページの答えを待っている間も接続コードを返す。Undoも共有するので、別のクライアントの編集を戻すことがある。
- サーバーを止めると、未保存のプロジェクトは失われる。

クライアントにも同じトークンを環境変数で渡す。クライアントを起動するシェルでも、上と同じ `export` を実行する。

Claude Codeでは `.mcp.json`（projectスコープ）に書く。先に `claude mcp add chiyogami` でstdioのサーバーを登録していたら、`claude mcp remove chiyogami` で消しておく。その登録（localスコープ）が `.mcp.json` より優先されるため。

```json
{
  "mcpServers": {
    "chiyogami": {
      "type": "http",
      "url": "http://127.0.0.1:8787/mcp",
      "headers": { "Authorization": "Bearer ${CHIYOGAMI_MCP_TOKEN}" }
    }
  }
}
```

Codex CLIでは次のように登録する。

```bash
codex mcp add chiyogami --url http://127.0.0.1:8787/mcp --bearer-token-env-var CHIYOGAMI_MCP_TOKEN
```

クライアントとの接続と、ページとの接続は別のものとして扱う。

- クライアントが終わっても、途中で切れても、ページとの接続は続く。次のクライアントは、接続コードを貼り直さずに同じページを扱える。
- クライアントが切れても、ツールの処理を始めた呼び出しは取り消さず、最後まで行う。始める前に切れた呼び出しは、行わないことがある。呼び出した側はどちらか分からないので、やり直す前に `get_project` で読み直す。
- ページが切れたときは、[ブリッジ](#ブリッジ)の決まりのとおり、以後の呼び出しはサーバーのプロジェクトに働く。
- サーバーを起動し直すと接続コードが変わるので、ページをつなぎ直す。トークンは同じファイルのものを使えば変わらない。トークンを変えたときは、登録したクライアントの環境変数も新しい値にして、クライアントを起動し直す。

## ツール

chiyogami-mcpはすべてを持つ。ページは読み取りツール（次の表の readOnly が true のもの）だけを持つ。

| ツール | 引数（`?` は省略可） | readOnly | destructive |
|---|---|---|---|
| `get_project` | なし | true | – |
| `get_pixels` | frame?, layer, x, y, width, height | true | – |
| `get_tiles` | layer, x, y, width, height | true | – |
| `preview_image` | image?, frame?, map?, x?, y?, width?, height?, scale?, tile_numbers? | true | – |
| `check_console` | console, image?, frame? | true | – |
| `get_console` | console | true | – |
| `set_pixels` | frame?, layer, x, y, rows | false | false |
| `draw_line` | frame?, layer, from, to, color | false | false |
| `draw_rectangle` | frame?, layer, from, to, color, filled? | false | false |
| `flood_fill` | frame?, layer, at, color | false | false |
| `copy_region` | frame?, layer, x, y, width, height, to, transform?, erase_source? | false | false |
| `add_frame` | after, duplicate?, duration_ms?, id? | false | false |
| `delete_frame` | frame | false | false |
| `update_frame` | frame, change | false | false |
| `set_range` | name, from, to, previous_name? | false | false |
| `delete_range` | image?, name | false | false |
| `add_layer` | above, name?, id? | false | false |
| `delete_layer` | layer | false | false |
| `update_layer` | layer, change | false | false |
| `set_color` | image?, index, rgba | false | false |
| `add_color` | image?, rgba | false | false |
| `delete_color` | image?, index | false | false |
| `rename_project` | name | false | false |
| `add_image` | name, width, height, palette, id?, layer_id?, frame_id? | false | false |
| `rename_image` | image, name | false | false |
| `delete_image` | image, discard_changes? | false | true |
| `set_tile_size` | image, tile_size? | false | false |
| `add_map` | name, width, height, tile_size, id?, layer_id? | false | false |
| `rename_map` | map, name | false | false |
| `delete_map` | map, discard_changes? | false | true |
| `set_tiles` | layer, x, y, rows, width?, height? | false | false |
| `apply_operations` | operations | false | false |
| `undo`、`redo` | steps? | false | false |
| `create_project` | name, discard_changes? | false | true |
| `open_project` | path, discard_changes? | false | true |
| `save_project` | path?, overwrite? | false | true |
| `export_sheet` | image?, path, columns?, overwrite? | false | true |
| `export_map` | map?, path, overwrite? | false | true |
| `connect_browser` | なし | false | false |

- `set_pixels` から `redo` までの行と、`save_project`、`export_sheet`、`export_map` は、ほかに `expected_revision` を必須とする。
- openWorldHintはすべてfalse。編集のdestructiveがfalseなのは、[履歴の上限](requirements.md#非機能要件)まではUndoで戻せるため。`rename_project` や `rename_image` は元の名前への改名で、`add_image` は `delete_image` で戻せる。タイルの大きさとマップも同じように戻せる。`delete_image` と `delete_map` は戻せないのでtrueにする。
- 知らない引数は無視せず拒否する。引数の誤りは、プロジェクトを開いていなくても先に `InvalidInput` を返す。`apply_operations` の各操作の中の誤りだけは、その操作の番が来た時に返す。ページは、プロジェクトを開いていない間（空の画面や切替中）は引数の誤りより先に `NoProject` を返す。プロジェクトが要らない `get_console` だけは、開いていなくても答え、引数の誤りは `InvalidInput` で断る。

### 引数の形

- 対象の画像は[層かコマ、または `image`](#対象の画像) で決まる。
- `frame` は `get_project` の `frames` にあるコマのUUID。対象の画像が1コマなら省略できる。複数あるときの省略は `InvalidInput`、存在しないIDは `InvalidReference` とし、正しいIDの調べ方を返す。画面の選択には依存しない。層と色の編集は、その画像の全コマに効く。`preview_image` だけは、`"all"`（小文字だけ）で[全コマ](#全コマの一覧)を指定できる。
- 層はID（`7c9e6679-7425-40de-944b-e07fc1f90ae7` のようなUUID）で指定する。順序が変わっても対象がずれない。
- 点は `[x, y]` で、左上の画素を `[0, 0]` とし、xは右、yは下へ増える。色は[ファイル](file-format.md)と同じ `#RRGGBBAA`、描画色はパレット番号とする。
- `rows` は1行を1つの文字列とし、1画素を16進2桁の番号で表す。`00` は消去、`..` はその画素を変えない。行の長さはすべて同じにし、1画素以上を書く。`get_pixels` も同じ形で返す（`..` は使わない）。
- `rows` の誤りと、範囲や[上限](requirements.md#p3の受入条件と上限)の超過は、位置と、収まる大きさにする方法を `message` に書く。
- `draw_rectangle` は外周だけを描き、`filled: true` で中も塗る。0番なら消去になる。
- `copy_region` は同じコマの同じ層の中で複製し、0番だけが配置先を残す（0番以外は完全透明の色でも複製する）。`transform` は `flip_x`、`flip_y`、`rotate_right` のどれか。`erase_source: true` で移動になり、`to` を元の左上にするとその場で反転・回転する。
- `copy_region` にマップの層を渡すと、単位はマスになり、同じ層の中でタイルを写す。空のマス（0）は配置先を残す。0で消し `null` で残す `set_tiles` とは意味が違う。空きも写したいときは、元の範囲を `get_tiles` で読み、その `rows` を `set_tiles` で置く（1万マスを超えるなら、全部を読み終えてから分けて置く）。先に配置先を消すと、元の範囲と重なる所のタイルを失う。`transform` か `frame` を渡すと `InvalidInput` で断る。`set_tiles` の1万マスの制限はない。
- `change` は `{"name":…}`、`{"visible":…}`、`{"locked":…}`、`{"position":…}` のどれか1つ。`position` は最下層を0とする移動後の位置。
- `add_layer` は、指定した層のすぐ上に空の層を足す。`name` を省くと[番号の名前](data-model.md#層とパレット)になる。`add_layer`・`delete_layer`・`update_layer` は、層のIDがマップのものならマップの層に働く。
- `add_frame` は、`after` のコマの直後に空のコマを足し、`duplicate: true` ならそのコマを複製する。`duration_ms` は表示時間（1〜60,000ミリ秒）で、省くと空のコマは100、複製は元のコマと同じになる。複製と一緒に渡せば、絵だけを複製して渡した時間にする。`id` を省くと自動で付く。`delete_frame` は `frame` を必ず指定する。
- `update_frame` は `frame` を必ず指定し、`change` に `position`（先頭を0とする移動後の位置）か `duration_ms` のちょうど一方を渡す。名前付き範囲の扱いと拒否する場合は[コマと範囲の編集](editor-core.md#コマと範囲の編集req-017)にある。
- `create_project` は名前だけを受け取り、画像のないプロジェクトを作る。画像は `add_image` で足す。`rename_project` はプロジェクトの名前を変える。画像やマップの改名と同じくUndoできず、成功すると履歴が消える。今と同じ名前への改名は変更ではなく、履歴もrevisionも変わらない。
- `add_image` は画像を末尾に足す。透明な層とコマを1つずつと、専用のパレットを持つ。`rename_image` と `delete_image` は `image` を必ず指定する。3つともUndoできず、成功すると[履歴が消える](editor-core.md#複数の画像と履歴)。今と同じ名前への改名は変更ではなく、履歴もrevisionも変わらない。
- `set_tile_size` の `tile_size` は `[幅, 高さ]` のピクセル数で、`null` か省略で[タイル](data-model.md#タイルreq-019)をやめる。`add_map` は、透明な層を1つ持つマップを末尾に足す。`width`・`height` はタイルの数、`tile_size` は1マスのピクセル数で、後から変えられない。[上限](requirements.md#p4の受入条件と上限)を超えれば、入るマスの数を示して断る。`rename_map` と `delete_map` は `map`（`get_project` の `maps` にあるマップのUUID）を必ず指定する。どれも画像の追加・改名・削除と同じくUndoできず、履歴を消す。
- `set_tiles` は、マップの1つの層に、左上を `x`・`y` とするタイルの並びを置く。単位はマス。`rows` は行ごとの番号の配列で、`[[1, 2], [5, null]]` のように書く。0は消し、`null` は今のタイルを残す。行の長さはすべて同じにする。`width`・`height` を渡すと、その範囲に `rows` を左上から繰り返し、余りは切る。省けば `rows` の大きさになる。範囲がマップの外に出れば全体を断る。1回に1万マスまで。`get_tiles` の `rows` はそのまま渡せる。
- 置ける番号は、画像の `tiles` の `first` から `count` 個。左から `c` 列、上から `r` 行（どちらも0から）のタイルは `first + c + r × columns`。マスと違う大きさのタイルや、ない番号が混じれば、最初に合わないマスの位置と番号を示して全体を断る。
- `set_range` は、両端のコマのID `from`、`to` を含む範囲に `name` を付ける。既存の範囲を直すときは `previous_name` に変更前の名前を渡し、名前と両端を一度に変える。`previous_name` を省くと追加になり、同じ名前があれば拒否する。
- `delete_color` は、どのコマ・層でも使っていない色だけを消す。使っていれば、その層の名前と最初のコマを示して断る。消した後は後ろの番号が1つずつ小さくなるので、続く呼び出しと、同じパッチの後の操作は新しい番号で指定する。絵の見た目は変わらない。
- `check_console` と `get_console` の `console` は `game_boy`、`game_boy_color`、`nes`、`snes` のどれか。毎回指定し、プロジェクトには保存しない。`check_console` で `frame` を省くと全コマを調べる。

### 対象の画像

層とコマのIDは[プロジェクト全体で重ならない](data-model.md)ので、どちらかを受け取る操作はそのIDだけで対象の画像またはマップが決まる。画素のツールにマップの層を、マスのツールに画像の層を渡すと `InvalidReference` で断り、合うツールの名前を示す。`copy_region` だけは、どちらの層も受け取る。`image`（`get_project` の `images` にある画像のUUID）は、どちらも受け取らない `delete_range`・`set_color`・`add_color`・`delete_color`・`export_sheet` と、コマを省ける `preview_image`・`check_console` だけに足す。画像が1件か、コマのIDで画像が決まるなら省略でき、0件や複数件なのに省けば `InvalidInput` とする。先頭や最後に使った画像を代わりに選ぶことはしない。`export_map` の `map` も同じ決まりで、マップが1つなら省略できる。

| `image` | `frame` | `preview_image` とCLIの `export` の対象 |
|---|---|---|
| あり | あり | コマがその画像にあれば、そのコマ。別の画像なら `InvalidReference` |
| あり | なし | その画像が1コマなら、そのコマ。複数なら `InvalidInput` |
| なし | あり | そのコマ |
| なし | なし | 画像が1件で1コマなら、そのコマ。それ以外は `InvalidInput` |

`preview_image` の `"all"` と、`frame` を省いた `check_console` は、画像だけを決める。`map` はマップを決め、`image`・`frame` と一緒に渡すと `InvalidInput` とする。層とコマ、または `set_range` の両端が別の画像のときも `InvalidReference` とする。拒否の `message` には、合わないIDとその画像のID、または足りない引数の名前と、正しいIDの調べ方（`get_project`、CLIでは `validate`）を書く。

### 操作の定義は1つ

`set_pixels` から `set_tiles` までの編集の操作は、coreの1つの型で定義し、MCPのツール、`apply_operations`、CLIのパッチが共有する。MCPのツールの説明と引数の定義は、この型から起動時に生成する。[読み取りツール](#ツール)の定義もcoreの1つのJSON（`crates/editor-core/src/read_tools.json`）で、MCPとページが共有する。

Codex CLIは1つの定義が5,000バイトを超えると削るので、どの定義もそれより小さく保つ。

### 1回の呼び出しとUndo

画像またはマップの中を変える個別の編集ツールは、呼び出し1回が1回のUndoになる。[`apply_operations`](#複数の操作をまとめた呼び出しreq-005012028)の履歴は、中の操作を個別に呼び出したときと同じになる。点の多い絵は `set_pixels` でまとめて渡す。結果が変わらない呼び出しは成功するが、履歴もrevisionも増えない。同じ層の表示またはロックを続けて切り替えた場合だけは、画面と同じく[1回にまとまる](editor-core.md#確定と履歴)。

`undo` と `redo` は、最後に編集した1つの画像かマップだけに行う。別の画像やマップの編集と、プロジェクトの改名、画像・マップの追加・改名・削除、タイルの大きさの変更は[履歴を消す](editor-core.md#複数の画像と履歴)。`undo` の説明にこれを書き、結果の `image_id` か `map_id` で、変わったものを返す。履歴はプロジェクトに1組なので、Undo・Redoの可否もプロジェクトに1組とする。

`steps` は戻す（やり直す）回数で、1〜4,294,967,295の整数。省くと1回で、範囲の外は `InvalidInput` で断る。残りの履歴が指定より少なければ、残りをすべて戻して成功し、結果の `steps` で実際の回数を返す。1回もできなければ `HistoryEmpty` で断る。revisionは戻した回数だけ進む。数えるのは履歴の件数なので、何も変えなかった操作と、1回にまとまった表示・ロックの切替の分だけ、操作の数より少なくなる。操作の数をそのまま渡すと、その前の編集まで戻ることがある。

### 複数の操作をまとめた呼び出し（REQ-005・012・028）

`apply_operations` は、CLIの[パッチ](#clireq-015)と同じ `operations` を受け取り、順に適用する。すべて成功するか、何も変えないかのどちらかになる。`op` に編集ツールの名前を、残りにそのツールの引数を書く。`expected_revision` は呼び出しに1つだけ渡す。

```json
{"expected_revision":"7f3a91c2-4","operations":[{"op":"add_frame","after":"8ae226ed-b6a8-4695-adfa-cba293d36485","id":"b1f7c0de-52a4-4f0e-9a3c-6d2e8f417a90"},{"op":"flood_fill","frame":"b1f7c0de-52a4-4f0e-9a3c-6d2e8f417a90","layer":"e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4","at":[0,0],"color":1}]}
```

- 履歴とrevisionは、1件ずつ呼び出したときと同じになる。`undo` は最後の操作から戻し、`steps` で何回分かをまとめて戻せる。画像の追加など[履歴を消す](editor-core.md#複数の画像と履歴)操作があれば、それより前へは戻れない。revisionは内容を変えた操作の数だけ進む。
- 足した層、コマ、画像、マップを同じ呼び出しで使うときは、パッチと同じくUUIDを決めて渡す。
- 失敗したら、[共通のエラー](#結果とエラー)に0から数えた番号 `operation` を加えて返す。前の操作が履歴を消していても、呼び出す前のUndoとRedoが残る。
- `delete_image` と `delete_map` は、ほかの操作を適用する前に、番号と個別のツールの名前を示して `InvalidInput` で断る。まとめると、前の操作で未保存になるため、ほぼいつも `discard_changes` が要る。クライアントが削除だけに許可を求めることもできなくなる。
- 引数の定義に入れるのは `op` の名前の一覧だけにする。全操作の引数の定義を並べると、Codex CLIが削る大きさを超えるため。
- 上限は[要件](requirements.md#p3の受入条件と上限)にある。stdioではrmcpが1行を16 MiBまでしか読まず、HTTPの要求の本文も同じ大きさまでにするので、MCPでは封筒を含む呼び出し全体がこの大きさに収まる必要がある。

### revision

revisionは `7f3a91c2-12` のような1つの文字列とし、プロジェクトを作成・開くたびに変わる32ビットの乱数と、[変更ごとに増える番号](editor-core.md#確定と履歴)をつなぐ。乱数があるので、別のプロジェクトや前のセッションの値は通らない。一致しなければ何も変えず、今の値を添えて `RevisionConflict` を返す。同じrevisionで編集を2つ送ると、先に届いた方だけが成功する。

### 結果とエラー

| ツール | 成功の結果 |
|---|---|
| `get_project`、`create_project`、`open_project` | revision、保存先 `path`（`--dir` からの相対パス。まだなければnull）、未保存の有無 `unsaved_changes`（この2つは、ページのプロジェクトには付かない）、プロジェクトの名前、画像の一覧 `images`、Undo・Redoの可否。`images` は1件でも配列で、画像ごとに `id`、名前、寸法、パレット、下から順の層、コマ順の `frames`（各コマの `id` と `duration_ms`）、[名前付き範囲](data-model.md#コマと範囲req-017)の `ranges`（`name` と両端のコマのID `from`・`to`）を持つ。タイルに切った画像だけが `tiles`（`first`、`columns`、`count`、`tile_size`）を持つ。マップのあるプロジェクトだけが `maps` を持ち、マップごとに `id`、名前、マスの数 `width`・`height`、`tile_size`、下から順の層を並べる。マスは含めない |
| `get_pixels`、`get_tiles` | revisionと `rows` |
| `preview_image` | PNG画像と、revision・範囲（マップではマス単位）・倍率（[縮小したマップ](#プレビュー)では1未満の小数）。`"all"` なら[全コマの位置](#全コマの一覧)の `frames` も返す |
| `check_console` | revisionと、[機種のチェック](#機種のチェックreq-022)の結果 |
| `get_console` | [機種の上限と色](#機種の上限と色req-012022)。プロジェクトの内容ではないので、revisionは付かない |
| 編集、`undo`、`redo` | revisionとUndo・Redoの可否。`add_layer` は新しい層のID `layer_id`、`add_frame` は新しいコマのID `frame_id`、`add_color` は新しい番号 `color_index`、`add_image` は `image_id`・`layer_id`・`frame_id`、`add_map` は `map_id`・`layer_id` も返す。`undo` と `redo` は、変わった画像の `image_id` かマップの `map_id` と、実際に戻した（やり直した）回数 `steps` も返す |
| `apply_operations` | 最後の操作の後のrevisionとUndo・Redoの可否。`added` に、追加した操作ごとの番号 `operation` と、上の行と同じIDか番号を並べる（例：`[{"operation":0,"frame_id":"…"}]`）。追加がなければ空の配列。どれもその操作が成功した時点の値で、後の `delete_color` などによる番号のずれや削除は反映しない |
| `save_project` | revision（保存では変わらない）と保存先 `path` |
| `export_sheet` | revision（変わらない）、PNGとJSONのパス `path`・`json_path`、寸法 `width`・`height`、`columns`、`rows`、コマ数 `frame_count` |
| `export_map` | revision（変わらない）、`.tmj` のパス `path` と、PNGのパス `image_paths`（全体、タイルの順） |

結果はテキスト1件のJSONとし、プレビューだけは画像を先に置く。`structuredContent` は使わない。Codex CLI 0.180.0は、これがあると画像を含む `content` を使わないため（2026-12-25にソースで確認）。

エラーは、経路によらず次のJSONにする。

```json
{"error":"LayerLocked","message":"the layer is locked; unlock it first with update_layer and {\"locked\": false}","revision":"7f3a91c2-4"}
```

`error` は種別、`message` は理由と次にすること、`revision` はプロジェクトが開いているときの今の値。接続中は、ページのプロジェクトの値が分かるときだけ付け、chiyogami-mcpのプロジェクトの値は付けない。それを添えると、ページの絵を見たまま切断後に別のプロジェクトを編集できてしまうため。`PageFailed` には付けない。種別は[coreのもの](editor-core.md#エラー)に、次の表のものを加える。

| 種別 | 返す条件 |
|---|---|
| `NoProject` | プロジェクトを開いていないのに、`get_console`・`connect_browser`・`create_project`・`open_project` 以外を求めた |
| `UnsavedChanges` | 未保存のプロジェクトがあるのに、作成・開く・画像かマップの削除を求めた |
| `PageFailed` | ブリッジそのものの失敗。待ち受けられない、ページが[待ち時間](requirements.md#p3の受入条件と上限)の内に答えない、途中で切れた、答えの形が違う、ページの中で予期しない失敗があった |
| `FileAccess` | 許可されていない場所・名前、ディレクトリなど通常のファイルでない保存先、書き出しで置き換えられないプロジェクトやリンク、または読み書きの失敗 |
| `FileExists`、`FileChanged` | 指定なしの上書き、開いた後に外で変わったファイルへの保存 |

`PageFailed` の `message` は、原因の後に次にすることを書く。読み取りなら、もう一度試し、続くなら人にページを見てつなぎ直してもらう。編集、作成、開くなら、適用されたか分からないので、やり直す前に `get_project` で確かめる。ページが切れていると `get_project` はchiyogami-mcpのプロジェクトで答えるため、そのときは先につなぎ直してもらうよう示す。

MCPは `isError: true` で返し、知らないツール名だけをJSON-RPCのエラーにする。WebMCPは投げずに `{ content, isError }` の形で返す。Chrome 159では投げた理由が呼び出し側に届かず、返した値は届くため（2026-12-25に確認）。ブリッジはページの結果をそのままMCPの結果にする。

### プロジェクトとファイル

同時に開くプロジェクトは1つ。最後の保存または開いた時から編集していれば未保存とみなし（Undoで元に戻しても未保存のまま）、`create_project`、`open_project`、`delete_image`、`delete_map` を拒否する。`discard_changes: true` で通す。画像とマップの削除はUndoできず、取り戻せるのは保存したファイルだけなので、同じ検査をする。この指定と `overwrite: true` は、利用者が失ってよいと認めたときだけ使う。開くことに失敗したら今のプロジェクトを残す。複数の案は、別の名前で保存してファイルに分ける。

開く・保存する場所は、`chiyogami-mcp --dir <ディレクトリ>` で1つだけ許可する。起動時に、ないディレクトリ、ディレクトリでないもの、2回以上の指定は、理由を標準エラーに出して起動しない。指定がなければ開く・保存を拒否し、作成・編集・プレビューだけを使える。保存の規則は[ファイル形式](file-format.md#mcpとcliの保存)に置く。

`chiyogami-mcp --version`（`-V`）は、サーバーを起動せず、`chiyogami-mcp 0.1.0` の形で版を標準出力に出して終わる。ほかの引数と一緒に指定すると、使い方の誤りとして起動しない。

### シートの書き出し（REQ-018・028）

独立MCPの `export_sheet` は、[対象の画像](#対象の画像)の全コマを1枚のPNGに並べ、座標のJSONを隣に書く。確定済みのプロジェクトを読むだけなので、成否によらずプロジェクト、履歴、revision、保存先、未保存の状態は変わらない。同じ列数なら、2つのファイルはCLIの `export-sheet` と1バイトも違わない。

- 検査は、revision、`--dir` の指定、書き出し先の場所、対象の画像、列数、名前と既存のファイルの順に行う。
- 書き出し先は `--dir` の中だけ。[場所の検査](file-format.md#mcpの保存)はプロジェクトの保存と共用する。ただし、ファイル自体がリンクならたどらず、行き先によらず拒否する。[名前の検査と保存](file-format.md#cliとmcpの書き出し)はCLIと共通。
- どちらか片方でも既にあれば、その呼び出しの `overwrite: true` がない限り両方とも書かない。`save_project` に渡した許可は引き継がない。
- 書き出しはパッチに含めない。ページにも渡さない。

### マップの書き出し（REQ-021・028）

独立MCPの `export_map` は、マップ1つをTiled形式の `.tmj` と[画像の組](file-format.md#マップの書き出しreq-021)にして書く。プロジェクトに触れないこと、検査の順、`--dir`、上書きの決まりは、[シート](#シートの書き出しreq-018028)と同じ。全てのファイルは、CLIの `export-map` と1バイトも違わない。

### プレビュー

`preview_image` は確定済みの可視層を合成し、範囲を整数倍に拡大するか、大きいマップなら整数分の1に縮小する。ドラッグ中の線や浮いた内容は含めない。範囲を省くと画像全体、倍率を省くと[上限](requirements.md#p3の受入条件と上限)に収まる最大の整数倍とする。一部だけ省いたときは、`x`・`y` は0、`width`・`height` は画像の端までとする。上限を超える倍率の指定は `ResourceLimit` で拒否する。

`map` を渡すと、マップの見えている層を、[各タイルの先頭のコマ](editor-core.md#タイルとマップreq-019020)で合成して見せる。`x`・`y`・`width`・`height` の単位はマスになる。

等倍で上限に入らないマップの範囲は、倍率を省けば、収まる最小の整数で割った大きさ（1/2、1/3、1/4）に[縮小する](editor-core.md#マップの縮小req-016020)。結果の `scale` は、小数第3位を切り捨てた `0.5`、`0.33`、`0.25` になり、1未満なら縮小した絵だと分かる。範囲はマス単位のまま返す。平均で縮めるため、細部が失われ、色が混ざる。全体の配置を確かめるのに使い、細部は範囲を絞って見るよう、ツールの説明に書く。倍率を指定して上限を超えれば `ResourceLimit` で断り、等倍で入るマスの数と、`scale` を省けることを示す。画像と[全コマの一覧](#全コマの一覧)は縮小しない。

透明な所には、いつも灰色2色の市松模様を敷く。半透明の画素はその上に合成する。2倍以上では、マスを絵の1画素の半分とし、絵の画素が必ず2色のマスを含むようにする。

| 倍率 | 市松模様 |
|---|---|
| 2倍以上の偶数 | 絵の1画素を縦横に2等分する |
| 3倍以上の奇数 | 縦横とも前半を端数切り捨て、残りを後半とする（3倍なら1と2）。隣の画素とも途切れない |
| 1倍、1倍未満 | 半分にできないため、返す絵の画素ごとに2色を交互に置く |

左上のマスは濃い方の灰色とし、画像の座標を基準にするため、範囲を変えても模様はずれない（縮小した絵だけは、返す絵の左上を基準にする）。2倍以上では、絵に市松と同じ灰色を使っていても、1画素の中が1色かどうかで透明と区別できる。1倍以下では区別できず、低い倍率では見誤りうる。ツールの説明に、範囲を絞って拡大するか、`get_pixels` で番号（透明は `00`）を確かめるよう書く。

#### タイルの番号

`tile_numbers: true` を渡すと、拡大した絵の上に、`set_tiles` で置くときの番号を重ねる。省略と `false` は、番号のない普通のプレビューになる。

- 各タイルの左上に、不透明な黒地に白い数字の札を置き、タイルの境目に1ピクセルの濃い灰色（`#3C3C3C`）の線を引く。数字は幅6・高さ10ピクセルで、倍率を上げても大きくしない。1ピクセル幅の細い字は[読み違えられた](decisions.md#タイル番号のプレビューreq-0160192027-01-01)ため使わない。
- 絵の大きさ、座標、`scale` の意味、答えのJSONは、番号のないときと同じ。札と線は絵の一部ではなく、タイルの左上を隠すので、隠れた所は番号なしで見るよう、ツールの説明に書く。
- 番号と線を付けるのは、範囲に全体が入るタイルだけとする。途中で切れたタイルと、端数の画素には付けない。`"all"` では、どのコマにも同じ番号が付く。

| 断る場合 | エラー | 示すこと |
|---|---|---|
| マップ | `InvalidInput` | 番号は `get_tiles` で読めること |
| タイルに分けていない画像 | `InvalidInput` | `set_tile_size` で分けること |
| 全体が入るタイルが範囲にない | `InvalidInput` | タイルの大きさ |
| 上限まで拡大しても札がタイルに入らない | `ResourceLimit` | 必要な倍率と、その倍率で入るタイルの数。全コマの一覧では、それが1コマだけを見たときの数であることと、1コマを選べることも示す |
| 必要な倍率では、細長いタイルが1枚も上限に入らない | `ResourceLimit` | `tile_numbers` を省き、`get_project` の `first` と `columns` から番号を計算すること |
| 指定した `scale` では札がタイルに入らない | `ResourceLimit` | 必要な倍率 |

札が入るかどうかは、範囲の中で最も大きい番号で決める。8×8ピクセルのタイルなら、3桁で4倍、4桁で5倍が要り、5倍で入るのは25×25枚まで。

#### 全コマの一覧

`"frame":"all"` は、全コマの同じ範囲を[シートと同じ計算](file-format.md#シートの配置と座標json)で行優先にすき間なく並べ、1枚の画像で返す。1コマのプロジェクトでも使える。倍率を省くと、全コマが[上限](requirements.md#p3の受入条件と上限)に収まる最大の整数倍をcoreが選び、列数はその倍率で横に入る最大とする。最後の行の余りは、透明な絵と見分けられるよう、市松模様を敷かず完全な透明にする。

結果の `frames` に、コマ順で `{"id":…,"position":6,"at":[0,160],"duration_ms":100}` を並べる。`position` は `update_frame` と同じ0からの位置、`at` は返した画像の中での左上の画素。1つのコマを指定した結果に `frames` は付かない。

1倍でも入らなければ `ResourceLimit` で拒否し、範囲を狭めるか1つのコマを選ぶよう促す。大き過ぎる倍率を指定したときは、使える最大の倍率も示す。256コマでは文が約24 KBになる。

## 機種のチェック（REQ-022）

`check_console` とCLIの `check` は、[画像の色](editor-core.md#ゲーム機のチェックreq-022)を機種の決まりと比べ、同じ形で答える。独立編集、ブリッジ、WebMCP、CLIで、`revision` のほかは同じ結果になる。

```json
{"revision":"7f3a91c2-4","tile_limit":4,"image_colors":{"used":5,"limit":4},"wrong_colors":[{"color":"#00000050","nearest":"#000000FF"}],"more_colors":0,"crowded_tiles":[{"frame":"8ae226ed-b6a8-4695-adfa-cba293d36485","tiles":[[64,0,5],[80,16,6]]}],"more_tiles":0}
```

- `wrong_colors` は、見えている層を重ねた後の色のうち、その機種にない色と、代わりに使う近い色。パレットにある色なら、AIは `set_color` で替える（使っている所がすべて変わる）。半透明を重ねた所ではパレットにない色が出るので、その時は各層の画素を見て直す。
- `crowded_tiles` は、色が `tile_limit` より多い8×8ピクセルの区切りをコマごとに `[左, 上, 色数]` で並べる。注意のないコマは出さない。AIは `get_pixels` で読んで描き直す。
- `image_colors` は、GBで絵全体の色数が超えた時だけ付く。
- 並べる件数には[上限](requirements.md#p4の受入条件と上限)があり、残りは `more_colors` と `more_tiles` に件数で出す。

### 機種の上限と色（REQ-012・022）

`get_console` は、描く前にパレットを決められるよう、機種の上限と色を返す。[検査](editor-core.md#ゲーム機のチェックreq-022)と同じ表の値なので、ここにある色と色数を守った絵は `check_console` で注意されない。

| 機種 | 答え |
|---|---|
| `nes` | `{"tile_limit":4,"colors":["#575757FF","#000C8EFF",…]}`（54色） |
| `game_boy` | `{"tile_limit":4,"image_limit":4}` |
| `game_boy_color` | `{"tile_limit":4}` |
| `snes` | `{"tile_limit":16}` |

- `tile_limit` は8×8ピクセルの区切りの色数で、透明も1色に数える。`image_limit` は絵の全コマの色数で、透明は数えない。
- `colors` の各色は、`add_color`・`set_color` の `rgba` にそのまま渡せる。`add_image` の `palette` は0番が透明と決まっているので、先頭に `#00000000` を置き、その後に使う色を並べる。`colors` の配列をそのまま渡すと `InvalidPalette` になる。`colors` のない機種では、不透明ならどの色でもよい。半透明はどの機種にもない。
- プロジェクトを開いていなくても、ページが空の画面や切替中でも答える。接続中は、ほかの読み取りツールと同じくページへ転送する。
- CLIには同じコマンドを設けない。

## ページとの接続

### ブリッジ

ブリッジはchiyogami-mcpに内蔵する。`connect_browser` が返す接続コード（`ポート-トークン`）を人がページの MCP メニューの Connect… ダイアログに貼ると、ページが `ws://127.0.0.1:ポート/トークン` へ接続する。つながっている間は、`connect_browser` のほかのすべてのツールが、同じ名前のままページのプロジェクトに働く（[ファイルを扱うツール](#接続中のファイル操作)はchiyogami-mcpと分担する）。つながっていなければchiyogami-mcpの中で実行する。ツール一覧の変更通知に応じないクライアント（Codex CLI）があるため、接続によって一覧を変えない。

chiyogami-mcpが開いているプロジェクトは接続中も保ち、切断後にそのまま使える。切断はページのボタンで人が行い、切断用のツールは設けない。接続コードはタブのsessionStorageに[配信先ごと](architecture.md#静的配信req-026)に置き、再読み込み後につなぎ直す。chiyogami-mcpが終わるとコードは使えなくなる。

メッセージの形の版を、WebSocketのサブプロトコル（`chiyogami.bridge.2`）で示す。ページとchiyogami-mcpの版が違えば接続そのものが失敗し、画面に同じ版かを確かめる案内が出る。形を変えるときは、この番号を上げる。

失敗したと答えた編集が後から適用されること、同じ編集が2回適用されることをできるだけ防ぐため、次のように扱う。

- 接続中かどうかは、呼び出しの順番が来た時に1回だけ見る。転送した呼び出しの途中で切れたら `PageFailed` を返し、chiyogami-mcpのプロジェクトで代わりに実行しない。
- ページが30秒以内に答えなければ、`PageFailed` を返して接続を切る。待っていたほかの呼び出しも失敗し、続けるには人がつなぎ直す。
- ページは切断を知ると、まだ適用していない編集と置き換えをやめる。
- 別のページがつながると、前のページとの接続はすぐに切り、送っていない呼び出しは捨てる。

既知の制限：

- 画面が固まって届いた呼び出しを読めずにいたページは、動き出したときに、切断を知る前にそれを適用することがある。そのため、編集と置き換えの失敗では、変わったかどうか分からないと示す。
- つないだまま何も送らない相手を、時間で切ることはしない。

### WebMCP

`document.modelContext.registerTool` で、[読み取りツール](#ツール)だけを登録する。ツールは呼び出し時に開いているプロジェクトを読む。プロジェクトを開いていない空の画面や、Replaceを押してから新しいプロジェクトが表示されるまでの切替中は、[`get_console`](#機種の上限と色req-012022) のほかは `NoProject` を返す。ファイルの読み込み中や、置き換えの確認中は、まだ開いている元のプロジェクトを読む。仕様の草案は `window.toolManager` へ移りつつあるが、Chrome 159にはまだない（2026-12-25に確認）。安定版に入ってから対応する。Chrome 159の `document.modelContext` も既定では無効で、機能フラグが要る（[実機確認](testing.md#webmcpの実機確認2026-12-26)）。ブラウザのエージェントが返した画像を画像として扱うかは未確認。

WebMCPが使えなくても、画面の編集と独立編集は動く。

### 公開サイトからの接続

公開サイト扱いにした手元のhttpsページから `ws://127.0.0.1` への接続を、画面なしのブラウザ（2026-12-25）と、人が許可の表示を操作する画面ありのブラウザ（2026-12-26）で試した。手順と詳しい結果は[検証](testing.md#公開サイト扱いのページからの接続)に置く。本物の公開サイトは未確認。

| ブラウザ | 結果 |
|---|---|
| Chrome 159 | ローカルネットワークの許可（`loopback-network`）を求める表示が出る。許可すればつながり、なければブロックされる。Originは公開側の値が届く |
| Firefox 161（画面あり） | 許可を求める表示が出て、許可するとつながる |
| Firefox 162（画面なし） | 許可を待ったまま進まない。WebSocketへの検査を切るとつながる。画面ありでは試していない |
| Safari | 未確認。httpsのページからの接続を認める要望（[WebKit 171934](https://bugs.webkit.org/show_bug.cgi?id=171934)）が未解決のため、つながらない見込み |

公開サイトから使うときは、chiyogami-mcpを `--allow-origin https://<公開先>` 付きで登録する。

## 安全性

次の仕組みで守る：接続コードを貼る操作（読み取りと編集の許可。画面にそう示す）、chiyogami-mcpの起動ごとのトークン、127.0.0.1での待ち受け、Origin検証（ループバックのhttpと `--allow-origin` で渡したもの）、ページの切断ボタン、MCPの編集での[操作の上限](requirements.md#p3の受入条件と上限)とrevisionの照合（保存を含む）、`--dir` によるファイルの制限、明示指定のない上書きの拒否。

[常駐するHTTPのサーバー](#常駐するhttpのサーバー)は、同じマシンのほかのプログラムやブラウザの中のサイトからも届くので、次の検査も加える。

- Bearerトークンのない、または違う要求は、ツールに渡す前に401で断る。同じマシンのほかの利用者に、`--dir` のファイルとページのプロジェクトを触らせないため。比べる時間から中身が分からないよう、一致しない位置によらず全部を比べる。
- `Host` がループバック（`localhost`、`127.0.0.1`、`::1`）でない要求は403で断る。DNSリバインディングを防ぐため。
- `Origin` の付いた要求は、`--allow-origin` に渡したものでも、トークンを見る前に403で断る。MCPのクライアントはブラウザのページではなく、ページが使うのはブリッジだけのため。
- トークンを知るプログラムは、つないだAIと同じことができる。通信は暗号化しないので、127.0.0.1の外へ転送しない。

任意のコードを実行するツールは公開しない。

## CLI（REQ-015）

`crates/editor-cli` が持つ。コマンド名は `chiyogami`。

```text
chiyogami validate <PROJECT>
chiyogami check    <PROJECT> --console <game_boy|game_boy_color|nes|snes> [--image UUID] [--frame UUID]
chiyogami apply    <PROJECT> --patch <FILE|-> --output <FILE> [--force]
chiyogami export   <PROJECT> [--image UUID] [--frame UUID] --output <FILE.png> [--force]
chiyogami export-sheet <PROJECT> [--image UUID] [--columns N] --output <FILE.png> [--force]
chiyogami export-map <PROJECT> [--map UUID] --output <FILE.tmj> [--force]
```

- `--version`（`-V`）は `chiyogami 0.1.0` の形で版を、`--help` は使い方を標準出力に出す。この2つだけはJSONにしない。
- 終了コードは0が成功、1が処理の失敗、2が使い方の誤り。
- 標準出力は成功でも失敗でも1行のJSON 1件。`apply` と `export` の成功は、書いたファイルを `{"output":"hero.png"}` で、`export-sheet` の成功は `{"output":"walk.png","json":"walk.json"}` で、`export-map` の成功は `{"output":"town.tmj","images":["town.png","town-tiles-1.png"]}` で返す。`check` の成功は[機種のチェック](#機種のチェックreq-022)の結果で、注意があっても終了コードは0になる。失敗は[共通のエラー](#結果とエラー)で、`revision` は付かない。
- 人向けの文は標準エラーに出し、成功なら何も出さない。使い方の誤りはclapの表示に従い、標準出力は空になる。
- 標準出力に書けなければ（パイプの相手が先に閉じた場合など）、理由を標準エラーに出して1で終わる。呼び出し側に結果が届いていないため。出力ファイルは、このとき既に書かれている。
- プロジェクト名やパスに含まれる制御文字（C0、DEL、C1）は、標準出力でも標準エラーでも `\u001b` の形で書く。端末でそのまま表示しても、文字の消去やタイトルの変更などの命令として働かないようにするため。JSONとしての値は変わらない。
- 既存の出力先は `--force` がなければ拒否する。入力と同じファイルでも同じ。書き方は[保存の規則](file-format.md#mcpとcliの保存)に従う。
- `validate` はプロジェクトの名前と、画像ごとの内容を並べた `images` と、マップがあれば `maps` を返す。形は `get_project` と同じ。
- `--image`、`--frame`、`--map` には `validate` が返したIDを指定する。省略の規則は[ツール](#対象の画像)と同じ。
- `export-sheet` は1つの画像の全コマを1枚のPNGに並べ、座標のJSONを隣に書く。1コマのプロジェクトでも使える。`--columns` を省くと[自動で配置](file-format.md#シートの配置と座標json)する。[出力先の検査と保存](file-format.md#cliとmcpの書き出し)では、どちらか片方でも既にあれば `--force` がない限り両方とも書かない。
- `export-map` はマップ1つを[Tiled形式のファイルと画像の組](file-format.md#マップの書き出しreq-021)で書く。1つでも既にあれば、`--force` がない限りどれも書かない。
- 触れる場所は呼び出した人の権限に従い、`--dir` は設けない。1コマのPNGを書き出せるのは画面とCLIだけで、独立MCPはシートとマップだけを書き出す。

`--patch -` は標準入力から読む。上限を超えても、入力が閉じるか次の塊が届くまでは拒否を返さずに待つ（既知の制限）。パッチは[1つの定義](#操作の定義は1つ)の操作を並べ、`op` にツールと同じ名前を書く。

```json
{"operations":[{"op":"add_layer","above":"e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4","id":"84a3ed87-a6c9-4b91-991f-aa967e1946c8"},{"op":"flood_fill","layer":"84a3ed87-a6c9-4b91-991f-aa967e1946c8","at":[0,0],"color":1}]}
```

操作は順に適用し、後の操作は前の結果を使える。足した層、コマ、画像、マップに続けて描くときは、パッチを書く側がUUIDを決めて `id`（`add_image` では `layer_id`・`frame_id` も、`add_map` では `layer_id` も）に渡し、後の操作で使う。`id` を省くと自動で付く。`delete_image` と `delete_map` に `discard_changes` は渡せない。結果は別のファイルに書き、上書きには `--force` が要るため。1つでも失敗したら出力ファイルを書かず、エラーに0から数えた番号 `operation` を加える。

[パッチ全体の上限](requirements.md#p3の受入条件と上限)の訪問数は、[操作ごとの推定訪問数](editor-core.md#描画)を足して検査する。

## 共同編集（P5）

ブラウザを状態の正本とし、つないだAIは、そのページで人がそのときできる編集だけを行う。AIの編集は画面にすぐ出て、自動保存され、人の編集と同じ1列の履歴に入る。条件は[要件](requirements.md#p5の受入条件と上限)に、選んだ理由は[決定事項](decisions.md#p5の決定事項)にある。

### 画面と自動保存への反映

編集の規則と結果の形は[独立編集と同じ](editor-core.md#外からの編集req-014028)。受けるかどうかは、ページの状態で決まる。

| ページの状態 | 扱い |
|---|---|
| プロジェクトがない、または待つ間にプロジェクトが替わった | `NoProject` で拒否する |
| 編集ページを開く途中、ほかのタブが編集を終えるのを待つ間 | `NotOpenInPage` で拒否し、開くまで待って読み直すよう示す |
| 編集ページ | 開いている画像かマップに、待たずに適用する。画面からの編集と同じ間隔で保存する |
| 管理ページ | 画面からの一覧の変更と同じ順番待ちに並ぶ。[最新の状態](file-format.md#複数のタブ)を取り込んでから適用し、保存を試みてから答える |
| 人が描いている途中 | `PreviewActive` で拒否する |

管理ページで最新かどうかを確かめられない間（保存先を使えない間など）は、何も変えず `PageFailed` にする。適用した後の保存だけが失敗したときは、画面からの編集と同じく手元に残し、画面に失敗を出して、成功を返す。

AIの編集の後も、人の選択はできるだけ保つ。

- 選択中の層とコマはIDで追い、なくなったら近いものに移る。色は番号のずれに従い、範囲は名前で追う。
- 内容が変わったら再生を止める。拒否された編集と、何も変えなかった編集では、再生を続ける。
- 開いているダイアログは残す。ただし、対象の色や範囲がなくなれば閉じ、コマの並びが変われば表示時間の入力を捨てる。残すと別のものを変えるため。

### 接続中のファイル操作

接続中の `create_project`・`open_project`・`save_project`・`export_sheet`・`export_map` は、ファイルをchiyogami-mcpが、プロジェクトの正本をページが受け持つ。`--dir` の範囲、上書きの条件、出力は独立編集と同じなので、同じプロジェクトなら同じファイルになる。

- 保存と書き出しは、確定済みのプロジェクトを書く。描いている線と浮いた内容は入らない。編集ページでも行える。
- 作成と開くは、管理ページでだけ通る。編集ページでは `NotOpenInPage` で拒否し、一覧へ戻ってもらうよう示す。置き換えるとページが保存し、画面に出してから答える。前のプロジェクトのために開いていたダイアログは閉じ、待っていた人の操作は新しいプロジェクトに加えない。
- 空の画面では、ほかのタブが先に保存したプロジェクトがあれば、置き換えずにそれを開いて拒否する。
- ほかのタブの編集は、管理ページからの保存には、最新を取り込んでから書くので必ず入る（ブラウザの保存先を使えない間は、ページにある内容を書く）。編集ページからの保存では、ほかの画像とマップは、画像の編集ページなら開いた時点、マップの編集ページなら[ほかのタブの保存](file-format.md#複数のタブ)を最後に取り込んだ時点の内容になる（既知の制限）。

chiyogami-mcpは、ページについて、最後に開くか保存したプロジェクトのID、その時のrevision、ファイルを1組だけ覚える。

- `save_project` の `path` は、同じプロジェクトなら省ける。人が別のプロジェクトに置き換えていれば `InvalidInput` で求める。
- 作成と開くは、覚えたrevisionから変わっていれば `UnsavedChanges` で拒否し、`discard_changes: true` で通す。一度も保存も開きもしていないプロジェクトも、未保存とみなす。ページを再読み込みするとrevisionの前半が変わるため、変更がなくても未保存とみなす。もう一度 `save_project` を呼べば通る。
- 書き出しは保存とみなさない。
