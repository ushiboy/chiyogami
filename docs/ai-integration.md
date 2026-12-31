# AI連携設計

P3で、CLI、MCPの独立編集、ページの読み取りを、P5で、ブリッジでつないだページの[共同編集](#共同編集p5)を実装した。受入条件と上限の値は[要件](requirements.md#p3の受入条件と上限)に、選んだ理由は[決定事項](decisions.md#p3の決定事項)にある。

## 2つの編集モード

独立編集（実装済み）：chiyogami-mcp（stdio）またはCLIがローカルのプロジェクトを開き、Rustコアで操作し、明示保存する。ブラウザとはファイルで受け渡す。

ページとの接続：WebMCPまたはchiyogami-mcpのブリッジで、ブラウザが開いているプロジェクトを扱う。ブリッジからは読み取りと編集ができ、編集は画面にすぐ反映される。WebMCPは読み取りだけを受け付ける。読めるのはそのページが持つプロジェクトなので、[ほかのタブ](file-format.md#複数のタブ)で編集中の画像は、管理ページでは最後に保存された内容、画像の編集ページではその画像を開いた時点の内容、マップの編集ページでは最後に保存された内容になる。外部AIがWebMCPに直接対応することは前提にしない。

## ツール

すべてchiyogami-mcpに実装済み。ページは読み取りツール（次の表の readOnly が true のもの）だけを持つ。

| ツール | 引数（`?` は省略可） | readOnly | destructive |
|---|---|---|---|
| `get_project` | なし | true | – |
| `get_pixels` | frame?, layer, x, y, width, height | true | – |
| `get_tiles` | layer, x, y, width, height | true | – |
| `preview_image` | image?, frame?, map?, x?, y?, width?, height?, scale? | true | – |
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
- `rows` の誤りは、行と画素を0から数えた位置（`rows[2]` など）と、行の長さの違いなら実際の長さと `rows[0]` の長さを `message` に書く。
- `set_pixels`・`get_pixels`・`set_tiles`・`get_tiles` が1回の[上限](requirements.md#p3の受入条件と上限)を超えたら、`message` に上限と、範囲を狭めるか何回かに分けることを書く。範囲が外に出たら、画像やマップの大きさを書く。
- `draw_rectangle` は外周だけを描き、`filled: true` で中も塗る。0番なら消去になる。
- `copy_region` は同じコマの同じ層の中で複製し、0番だけが配置先を残す（0番以外は完全透明の色でも複製する）。`transform` は `flip_x`、`flip_y`、`rotate_right` のどれか。`erase_source: true` で移動になり、`to` を元の左上にするとその場で反転・回転する。
- `change` は `{"name":…}`、`{"visible":…}`、`{"locked":…}`、`{"position":…}` のどれか1つ。`position` は最下層を0とする移動後の位置。
- `add_layer` は、指定した層のすぐ上に空の層を足す。`name` を省くと[番号の名前](data-model.md#p2の設計複数層層操作パレット編集を実装済み)になる。空白だけの名前は `InvalidLayerName`、300バイトを超える名前は `NameTooLong` で断る。`add_layer`・`delete_layer`・`update_layer` は、層のIDがマップのものならマップの層に働く。
- `add_frame` は、`after` のコマの直後に空のコマを足し、`duplicate: true` ならそのコマを複製する。`duration_ms` は表示時間（1〜60,000ミリ秒）で、省くと空のコマは100、複製は元のコマと同じになる。複製と一緒に渡せば、絵だけを複製して渡した時間にする。範囲の外は `InvalidInput` で断る。`id` を省くと自動で付く。`delete_frame` は `frame` を必ず指定する。拒否する場合は[コマの追加と削除](editor-core.md#コマの追加と削除req-017)にある。
- `update_frame` は `frame` を必ず指定し、`change` に `position`（先頭を0とする移動後の位置）か `duration_ms` のちょうど一方を渡す。名前付き範囲の扱いと拒否する場合は[コマの並べ替えと表示時間](editor-core.md#コマの並べ替えと表示時間req-017)にある。
- `create_project` は名前だけを受け取り、画像のないプロジェクトを作る。画像は `add_image` で足す。`rename_project` はプロジェクトの名前を変える。画像やマップの改名と同じくUndoできず、成功すると履歴が消える。今と同じ名前への改名は変更ではなく、履歴もrevisionも変わらない。
- `add_image` は画像を末尾に足す。透明な層とコマを1つずつと、専用のパレットを持つ。`rename_image` と `delete_image` は `image` を必ず指定する。3つともUndoできず、成功すると[履歴が消える](editor-core.md#複数の画像と履歴)。今と同じ名前への改名は変更ではなく、履歴もrevisionも変わらない。
- `set_tile_size` の `tile_size` は `[幅, 高さ]` のピクセル数で、`null` か省略で[タイル](data-model.md#タイルreq-019)をやめる。`add_map` は、透明な層を1つ持つマップを末尾に足す。`width`・`height` はタイルの数、`tile_size` は1マスのピクセル数で、後から変えられない。[上限](requirements.md#p4の受入条件と上限)を超えれば、入るマスの数を示して断る。`rename_map` と `delete_map` は `map`（`get_project` の `maps` にあるマップのUUID）を必ず指定する。どれも画像の追加・改名・削除と同じくUndoできず、履歴を消す。
- `set_tiles` は、マップの1つの層に、左上を `x`・`y` とするタイルの並びを置く。単位はマス。`rows` は行ごとの番号の配列で、`[[1, 2], [5, null]]` のように書く。0は消し、`null` は今のタイルを残す。行の長さはすべて同じにする。`width`・`height` を渡すと、その範囲に `rows` を左上から繰り返し、余りは切る。省けば `rows` の大きさになる。範囲がマップの外に出れば全体を断る。1回に1万マスまで。`get_tiles` の `rows` はそのまま渡せる。
- 置ける番号は、画像の `tiles` の `first` から `count` 個。左から `c` 列、上から `r` 行（どちらも0から）のタイルは `first + c + r × columns`。マスと違う大きさのタイルや、ない番号が混じれば、最初に合わないマスの位置と番号を示して全体を断る。
- `set_range` は、両端のコマのID `from`、`to` を含む範囲に `name` を付ける。既存の範囲を直すときは `previous_name` に変更前の名前を渡し、名前と両端を一度に変える。`previous_name` を省くと追加になり、同じ名前があれば拒否する。拒否する場合は[名前付き範囲の編集](editor-core.md#名前付き範囲の編集req-017)にある。
- `delete_color` は、どのコマ・層でも使っていない色だけを消す。使っていれば、その層の名前と最初のコマを示して断る。消した後は後ろの番号が1つずつ小さくなるので、続く呼び出しと、同じパッチの後の操作は新しい番号で指定する。絵の見た目は変わらない。
- `check_console` と `get_console` の `console` は `game_boy`、`game_boy_color`、`nes`、`snes` のどれか。毎回指定し、プロジェクトには保存しない。`check_console` で `frame` を省くと全コマを調べる。

### 対象の画像

層とコマのIDは[プロジェクト全体で重ならない](data-model.md)ので、どちらかを受け取る操作はそのIDだけで対象の画像またはマップが決まる。画素のツールにマップの層を、マスのツールに画像の層を渡すと `InvalidReference` で断り、合うツールの名前を示す。`image`（`get_project` の `images` にある画像のUUID）は、どちらも受け取らない `delete_range`・`set_color`・`add_color`・`delete_color`・`export_sheet` と、コマを省ける `preview_image`・`check_console` だけに足す。画像が1件か、コマのIDで画像が決まるなら省略でき、0件や複数件なのに省けば `InvalidInput` とする。先頭や最後に使った画像を代わりに選ぶことはしない。`export_map` の `map` も同じ決まりで、マップが1つなら省略できる。

| `image` | `frame` | `preview_image` とCLIの `export` の対象 |
|---|---|---|
| あり | あり | コマがその画像にあれば、そのコマ。別の画像なら `InvalidReference` |
| あり | なし | その画像が1コマなら、そのコマ。複数なら `InvalidInput` |
| なし | あり | そのコマ |
| なし | なし | 画像が1件で1コマなら、そのコマ。それ以外は `InvalidInput` |

`preview_image` の `"all"` と、`frame` を省いた `check_console` は、画像だけを決める。`map` はマップを決め、`image`・`frame` と一緒に渡すと `InvalidInput` とする。層とコマ、または `set_range` の両端が別の画像のときも `InvalidReference` とする。拒否の `message` には、合わないIDとその画像のID、または足りない引数の名前と、正しいIDの調べ方（`get_project`、CLIでは `validate`）を書く。

### 操作の定義は1つ

`set_pixels` から `set_tiles` までの25種類は、coreの1つの型 [`Operation`](editor-core.md#jsonの操作req-012015)（実装済み）で定義する。MCPのツールの名前・説明・引数の定義は、この型と型に付けた英語の説明から起動時に生成し、共通の `expected_revision` と、そのツールの1回の呼び出しが最大で1回のUndoになることの説明（プロジェクトの改名、画像とマップの追加・改名・削除とタイルの大きさを除く）を足す。`delete_image` と `delete_map` には、パッチにない `discard_changes` も足す。`tools/list` のツール配列は空白なしのJSONで、40個・47,572バイト。最も大きい定義は `preview_image` の2,399バイトで（`copy_region` は2,173、`apply_operations` は1,962、`set_tiles` は1,849、`update_layer` は1,824、`add_image` は1,664）、Codex CLIが削る5,000バイトに届かない（2026-12-31）。CLIのパッチと[`apply_operations`](#複数の操作をまとめた呼び出しreq-005012028)も同じ型を読む。

[読み取りツール](#ツール)の名前・説明・引数の定義は、coreの1つのJSON（`crates/editor-core/src/read_tools.json`、実装済み）とする。MCPはそのまま使い、ページはWasmの `readTools()` から受け取るため、TypeScriptに同じ定義を書かない。引数を解釈する型 [`Read`](editor-core.md#プロジェクトの読み取りreq-016) とJSONが一致することはcoreのテストで確かめる。

### 1回の呼び出しとUndo

画像またはマップの中を変える個別の編集ツールは、呼び出し1回が1回のUndoになる。[`apply_operations`](#複数の操作をまとめた呼び出しreq-005012028)の履歴は、中の操作を個別に呼び出したときと同じになる。点の多い絵は `set_pixels` でまとめて渡す。結果が変わらない呼び出しは成功するが、履歴もrevisionも増えない。同じ層の表示またはロックを続けて切り替えた場合だけは、画面と同じく[1回にまとまる](editor-core.md#確定と履歴)。切り替えて元に戻すと履歴は残らず、次のUndoはその前の編集を戻す。

`undo` と `redo` は、最後に編集した1つの画像かマップだけに行う。別の画像やマップの編集と、プロジェクトの改名、画像・マップの追加・改名・削除、タイルの大きさの変更は[履歴を消す](editor-core.md#複数の画像と履歴)。`undo` の説明にこれを書き、結果の `image_id` か `map_id` で、変わったものを返す。履歴はプロジェクトに1組なので、Undo・Redoの可否もプロジェクトに1組とする。

`steps` は戻す（やり直す）回数で、1〜4,294,967,295の整数。省くと1回で、範囲の外は `InvalidInput` で断る。残りの履歴が指定より少なければ、残りをすべて戻して成功し、結果の `steps` で実際の回数を返す。1回もできなければ `HistoryEmpty` で断る。revisionは戻した回数だけ進む。数えるのは履歴の件数なので、何も変えなかった操作と、1回にまとまった表示・ロックの切替の分だけ、操作の数より少なくなる。操作の数をそのまま渡すと、その前の編集まで戻ることがある。

### 複数の操作をまとめた呼び出し（REQ-005・012・028）

`apply_operations` は、CLIの[パッチ](#clireq-015)と同じ `operations` を受け取り、[core](editor-core.md#パッチreq-015)で順に適用する。すべて成功するか、何も変えないかのどちらかになる。`op` に編集ツールの名前を、残りにそのツールの引数を書く。`expected_revision` は呼び出しに1つだけ渡す。

```json
{"expected_revision":"7f3a91c2-4","operations":[{"op":"add_frame","after":"8ae226ed-b6a8-4695-adfa-cba293d36485","id":"b1f7c0de-52a4-4f0e-9a3c-6d2e8f417a90"},{"op":"flood_fill","frame":"b1f7c0de-52a4-4f0e-9a3c-6d2e8f417a90","layer":"e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4","at":[0,0],"color":1}]}
```

- 履歴とrevisionは、1件ずつ呼び出したときと同じになる。`undo` は最後の操作から戻し、`steps` で何回分かをまとめて戻せる。画像の追加など[履歴を消す](editor-core.md#複数の画像と履歴)操作があれば、それより前へは戻れない。revisionは内容を変えた操作の数だけ進む。
- 足した層、コマ、画像、マップを同じ呼び出しで使うときは、パッチと同じくUUIDを決めて渡す。
- 失敗したら、[共通のエラー](#結果とエラー)に0から数えた番号 `operation` を加えて返す。前の操作が履歴を消していても、呼び出す前のUndoとRedoが残る。
- `delete_image` と `delete_map` は、ほかの操作を適用する前に、番号と個別のツールの名前を示して `InvalidInput` で断る。まとめると、前の操作で未保存になるため、ほぼいつも `discard_changes` が要る。クライアントが削除だけに許可を求めることもできなくなる。
- 引数の定義に入れるのは `op` の名前の一覧だけにする。25種類の引数の定義を並べると約21 KBになり、Codex CLIが削る大きさを超えるため。一覧は操作の型から作る。
- 上限は[要件](requirements.md#p3の受入条件と上限)にある。rmcpが1行を16 MiBまでしか読まないので、MCPでは封筒を含む呼び出し全体がこの大きさに収まる必要がある。

### revision

revisionは `7f3a91c2-12` のような1つの文字列とし、プロジェクトを作成・開くたびに変わる32ビットの乱数と、[編集セッションの番号](editor-core.md#バッチと履歴)をつなぐ。乱数は、MCPサーバーとページのWasmがそれぞれ作り（実装済み）、照合は[core](editor-core.md#revisionの照合req-028)が行う（実装済み）。一致しなければ何も変えず、今の値を添えて `RevisionConflict` を返す。同じrevisionで編集を2つ送ると、先に届いた方だけが成功する。

### 結果とエラー

| ツール | 成功の結果 |
|---|---|
| `get_project`、`create_project`、`open_project` | revision、保存先 `path`（`--dir` からの相対パス。まだなければnull）、未保存の有無 `unsaved_changes`（`path` と `unsaved_changes` は、ページと接続中は付かない）、プロジェクトの名前、画像の一覧 `images`、Undo・Redoの可否。`images` は1件でも配列で、画像ごとに `id`、名前、寸法、パレット、下から順の層、コマ順の `frames`（各コマの `id` と `duration_ms`）、[名前付き範囲](data-model.md#コマと範囲req-017)の `ranges`（`name` と両端のコマのID `from`・`to`）を持つ。タイルに切った画像だけが `tiles`（`first`、`columns`、`count`、`tile_size`）を持つ。マップのあるプロジェクトだけが `maps` を持ち、マップごとに `id`、名前、マスの数 `width`・`height`、`tile_size`、下から順の層を並べる。マスは含めない |
| `get_pixels`、`get_tiles` | revisionと `rows` |
| `preview_image` | PNG画像と、revision・範囲（マップではマス単位）・倍率（[縮小したマップ](#プレビュー)では1未満の小数）。`"all"` なら[全コマの位置](#全コマの一覧)の `frames` も返す |
| `check_console` | revisionと、[機種のチェック](#機種のチェックreq-022)の結果 |
| `get_console` | [機種の上限と色](#機種の上限と色req-012022)。プロジェクトの内容ではないので、revisionは付かない |
| 編集、`undo`、`redo` | revisionとUndo・Redoの可否。[coreの適用結果](editor-core.md#p1の編集単位req-001003005027)に追加があれば、`add_layer` は新しい層のID `layer_id`、`add_frame` は新しいコマのID `frame_id`、`add_color` は新しい番号 `color_index`、`add_image` は `image_id`・`layer_id`・`frame_id`、`add_map` は `map_id`・`layer_id` も返す。`undo` と `redo` は、変わった画像の `image_id` かマップの `map_id` と、実際に戻した（やり直した）回数 `steps` も返す |
| `apply_operations` | 最後の操作の後のrevisionとUndo・Redoの可否。`added` に、追加した操作ごとの番号 `operation` と、上の行と同じIDか番号を並べる（例：`[{"operation":0,"frame_id":"…"}]`）。追加がなければ空の配列。どれもその操作が成功した時点の値で、後の `delete_color` などによる番号のずれや削除は反映しない |
| `save_project` | revision（保存では変わらない）と保存先 `path` |
| `export_sheet` | revision（変わらない）、PNGとJSONのパス `path`・`json_path`、寸法 `width`・`height`、`columns`、`rows`、コマ数 `frame_count` |
| `export_map` | revision（変わらない）、`.tmj` のパス `path` と、PNGのパス `image_paths`（全体、タイルの順） |

保存先と未保存の有無は、chiyogami-mcpが自分のプロジェクトを答えるときに足す。残りはcoreが返す。ページと接続中は、`get_project`、`create_project`、`open_project` のどれも、ページの答えをそのまま返すので、この2つの項目はない（nullやfalseでもない）。ページのWebMCPの `get_project` も同じ。接続中の `save_project` と書き出しの結果は、独立編集と同じ形になる。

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

MCPは `isError: true` で返し、知らないツール名だけをJSON-RPCのエラーにする。WebMCPは投げずに `{ content, isError }` の形で返す。Chrome 159では投げた理由が呼び出し側に届かず、返した値は届くため（2026-12-25に確認）。ブリッジはページの結果をそのままMCPの結果にする。どちらも実装済み。

ページの引数は、渡された値をJSONにしてWasmの中で解釈する。JSONで表せないNaN・無限大・BigIntは、消えて省略扱いにならないよう文字列にして渡し、型違いとして拒否する。

### プロジェクトとファイル

同時に開くプロジェクトは1つ。最後の保存または開いた時から編集していれば未保存とみなし（Undoで元に戻しても未保存のまま）、`create_project`、`open_project`、`delete_image`、`delete_map` を拒否する。`discard_changes: true` で通す。画像とマップの削除はUndoできず、取り戻せるのは保存したファイルだけなので、同じ検査をする。この指定と `overwrite: true` は、利用者が失ってよいと認めたときだけ使うよう、ツールの説明と拒否の文に書く。開くことに失敗したら今のプロジェクトを残す。複数の案は、別の名前で保存してファイルに分ける。プロジェクトを選ぶ引数は設けず、必要になったら省略可能な引数として足す。

開く・保存する場所は、`chiyogami-mcp --dir <ディレクトリ>` で1つだけ許可する。起動時に、ないディレクトリ、ディレクトリでないもの、2回以上の指定は、理由を標準エラーに出して起動しない。指定がなければ開く・保存を拒否し、作成・編集・プレビューだけを使える。保存の規則は[ファイル形式](file-format.md#mcpとcliの保存)に置く。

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

`map` を渡すと、マップの見えている層を、[各タイルの先頭のコマ](editor-core.md#マップへの描画req-020)で合成して見せる。`x`・`y`・`width`・`height` の単位はマスになる。

等倍で上限に入らないマップの範囲は、倍率を省けば、収まる最小の整数で割った大きさ（1/2、1/3、1/4）に[縮小する](editor-core.md#マップの縮小req-016020)。結果の `scale` は、小数第3位を切り捨てた `0.5`、`0.33`、`0.25` になり、1未満なら縮小した絵だと分かる。範囲はマス単位のまま返す。平均で縮めるため、細部が失われ、色が混ざる。全体の配置を確かめるのに使い、細部は範囲を絞って見るよう、ツールの説明に書く。倍率を指定して上限を超えれば `ResourceLimit` で断り、等倍で入るマスの数と、`scale` を省けることを示す。画像と[全コマの一覧](#全コマの一覧)は縮小しない。

透明な所には、いつも灰色2色の市松模様を敷く。半透明の画素はその上に合成する。2倍以上では、マスを絵の1画素の半分とし、絵の画素が必ず2色のマスを含むようにする。

| 倍率 | 市松模様 |
|---|---|
| 2倍以上の偶数 | 絵の1画素を縦横に2等分する |
| 3倍以上の奇数 | 縦横とも前半を端数切り捨て、残りを後半とする（3倍なら1と2）。隣の画素とも途切れない |
| 1倍、1倍未満 | 半分にできないため、返す絵の画素ごとに2色を交互に置く |

左上のマスは濃い方の灰色とし、画像の座標を基準にするため、範囲を変えても模様はずれない（縮小した絵だけは、返す絵の左上を基準にする）。2倍以上では、絵に市松と同じ灰色を使っていても、1画素の中が1色かどうかで透明と区別できる。1倍以下では区別できず、低い倍率では見誤りうる。ツールの説明に、範囲を絞って拡大するか、`get_pixels` で番号（透明は `00`）を確かめるよう書く。

#### 全コマの一覧

`"frame":"all"` は、全コマの同じ範囲を[シートと同じ計算](file-format.md#シートの配置と座標json)で行優先にすき間なく並べ、1枚の画像で返す。1コマのプロジェクトでも使える。倍率を省くと、全コマが[上限](requirements.md#p3の受入条件と上限)に収まる最大の整数倍をcoreが選び、列数はその倍率で横に入る最大とする。市松模様はどのコマでも単独のプレビューと同じ位置になる。最後の行の余りは、透明な絵と見分けられるよう、市松模様を敷かず完全な透明にする。

結果の `frames` に、コマ順で `{"id":…,"position":6,"at":[0,160],"duration_ms":100}` を並べる。`position` は `update_frame` と同じ0からの位置、`at` は返した画像の中での左上の画素。1つのコマを指定した結果に `frames` は付かない。

1倍でも入らなければ `ResourceLimit` で拒否し、範囲を狭めるか1つのコマを選ぶよう促す。大き過ぎる倍率を指定したときは、使える最大の倍率も示す。256コマでは文が約24 KBになる（[計測](testing.md#aiからの書き出しと一覧)）。

## 機種のチェック（REQ-022）

`check_console` とCLIの `check` は、[画像の色](editor-core.md#ゲーム機のチェックreq-022)を機種の決まりと比べ、同じ形で答える。独立編集、ブリッジ、WebMCP、CLIで、`revision` のほかは同じ結果になる。

```json
{"revision":"7f3a91c2-4","tile_limit":4,"image_colors":{"used":5,"limit":4},"wrong_colors":[{"color":"#00000050","nearest":"#000000FF"}],"more_colors":0,"crowded_tiles":[{"frame":"8ae226ed-b6a8-4695-adfa-cba293d36485","tiles":[[64,0,5],[80,16,6]]}],"more_tiles":0}
```

- `wrong_colors` は、見えている層を重ねた後の色のうち、その機種にない色と、代わりに使う近い色。パレットにある色なら、AIは `set_color` で替える（使っている所がすべて変わる）。半透明を重ねた所ではパレットにない色が出るので、その時は各層の画素を見て直す。
- `crowded_tiles` は、色が `tile_limit` より多い8×8ピクセルの区切りをコマごとに `[左, 上, 色数]` で並べる。注意のないコマは出さない。AIは `get_pixels` で読んで描き直す。
- `image_colors` は、GBで絵全体の色数が超えた時だけ付く。
- 並べる件数には[上限](requirements.md#p4の受入条件と上限)があり、残りは `more_colors` と `more_tiles` に件数で出す。
- 答えの大きさは、[試用のプロジェクト](testing.md#ゲーム機のチェックの検証2026-12-28)の128×64の画像で約1 KB、32×32・32コマの歩行素材で約3 KB。

### 機種の上限と色（REQ-012・022）

`get_console` は、描く前にパレットを決められるよう、機種の上限と色を返す。[検査](editor-core.md#ゲーム機のチェックreq-022)と同じ表の値なので、ここにある色と色数を守った絵は `check_console` で注意されない。

| 機種 | 答え |
|---|---|
| `nes` | `{"tile_limit":4,"colors":["#575757FF","#000C8EFF",…]}`（54色、675バイト） |
| `game_boy` | `{"tile_limit":4,"image_limit":4}` |
| `game_boy_color` | `{"tile_limit":4}` |
| `snes` | `{"tile_limit":16}` |

- `tile_limit` は8×8ピクセルの区切りの色数で、透明も1色に数える。`image_limit` は絵の全コマの色数で、透明は数えない。
- `colors` の各色は、`add_color`・`set_color` の `rgba` にそのまま渡せる。`add_image` の `palette` は0番が透明と決まっているので、先頭に `#00000000` を置き、その後に使う色を並べる。`colors` の配列をそのまま渡すと `InvalidPalette` になる。`colors` のない機種では、不透明ならどの色でもよい。半透明はどの機種にもない。
- プロジェクトを開いていなくても、ページが空の画面や切替中でも答える。接続中は、ほかの読み取りツールと同じくページへ転送する。
- CLIには同じコマンドを設けない。

## ページとの接続

### ブリッジ（実装済み）

ブリッジはchiyogami-mcpに内蔵する。`connect_browser` が返す接続コード（`ポート-トークン`）を人がページの MCP メニューの Connect… ダイアログに貼ると、ページが `ws://127.0.0.1:ポート/トークン` へ接続する。ページがつながっている間は、[ファイルを扱うツール](#接続中のファイル操作実装済み)を除き、[読み取りと編集のツール](#ツール)（`apply_operations`・`undo`・`redo` を含む）を同じ名前のままページへ転送し、つながっていなければchiyogami-mcpの中で実行する。ツール一覧の変更通知に応じないクライアント（Codex CLI）があるため、接続によって一覧を変えない。引数は、JSONの文字のまま1つの文字列として送る。ページがJSONとして読み直すと、`2.0` が `2` に変わるため。ページは `apps/web/src/webmcp/tools.ts` の `bridgeTools` で、読み取りをWebMCPと同じ処理で、ほかを[編集の入口](#画面と自動保存への反映実装済み)で実行し、`{ content, isError }` の結果をそのまま返す。

メッセージの形の版を、WebSocketのサブプロトコル（`chiyogami.bridge.2`）で示す。ページとchiyogami-mcpの版が違えば接続そのものが失敗し、画面に同じ版かを確かめる案内が出る。古い形は受け付けない。形を変えるときは、この番号を上げる。つながった後に読めない呼び出しが届いたら、ページは版をそろえるよう書いた `failed` をすぐ返し、呼び出しの番号も読めなければ切断する。chiyogami-mcpも、読めない答えを送ったページとの接続を切り、待っている呼び出しを `PageFailed` にする。

接続コードはタブのsessionStorageに[配信先ごと](architecture.md#静的配信req-026)に置き、再読み込み後につなぎ直す。chiyogami-mcpが終わるとコードは使えなくなる。

切断はページのボタンで人が行い、切断用のツールは設けない。ページを閉じたときも切れる。`connect_browser` だけは接続中もchiyogami-mcpが答える。成功の結果は接続コードの文だけで、JSONでなく、revisionも付かない。判断にはツールの種類（読み取り、編集、保存など）を使い、ツール名の一覧を別に持たない。chiyogami-mcpが開いているプロジェクトは接続中も保ち、切断後にそのまま使える。

接続中かどうかは、プロジェクトを触る順番が回ってきた時点で1回だけ見て、そのまま待たずに、転送か実行をする。このため、拒否した編集が後から実行されることも、同じ編集が2回実行されることもない。転送した呼び出しの途中で切れたら `PageFailed` を返し、chiyogami-mcpのプロジェクトで代わりに実行することはしない。ページも、切れたら順番待ちの編集をやめ、切断後に適用しない。ページが30秒以内に答えなければ、`PageFailed` を返すと同時に、そのページとの接続を切る。ページは切断を知ってまだ適用していない編集と置き換えをやめるので、失敗と答えた後に実行されない。その接続で待っていたほかの呼び出しも失敗し、続けるには人がつなぎ直す。それまでの間、待っているのはその呼び出しだけで、ほかの呼び出しは進む。ただし、画面が固まって届いた呼び出しを読めずにいたページは、動き出したときに、切断を知る前にそれを適用することがある（既知の制限）。そのため、編集と置き換えの失敗では、変わったかどうか分からないと示す。ただし、[ファイルを扱うツール](#接続中のファイル操作実装済み)が待つ間は、保存と置き換えの順番が入れ替わらないよう、後の呼び出しも待つ。別のページがつながると、前のページとの接続はすぐに切り、まだ送っていない呼び出しは捨てる。失敗と答えた編集が、後から前のページに入らないようにするため。呼び出しの番号は接続をまたいで使い回さない。待ち受けが一時的に失敗したら（開けるファイルの数が足りない場合など）、少し待って続ける。つないだまま何も送らない相手を時間で切ることはしない（既知の制限）。

### WebMCP（実装済み）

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

実装済み：接続コードを貼る操作（読み取りと編集の許可。画面にそう示す）、chiyogami-mcpの起動ごとのトークン、127.0.0.1での待ち受け、Origin検証（ループバックのhttpと `--allow-origin` で渡したもの）、ページの切断ボタン、MCPの編集での[操作の上限](requirements.md#p3の受入条件と上限)とrevisionの照合（保存を含む）、`--dir` によるファイルの制限、明示指定のない上書きの拒否。任意のコードを実行するツールは公開しない。

## CLI（REQ-015）

実装済み（`crates/editor-cli`、コマンド名は `chiyogami`）。

```text
chiyogami validate <PROJECT>
chiyogami check    <PROJECT> --console <game_boy|game_boy_color|nes|snes> [--image UUID] [--frame UUID]
chiyogami apply    <PROJECT> --patch <FILE|-> --output <FILE> [--force]
chiyogami export   <PROJECT> [--image UUID] [--frame UUID] --output <FILE.png> [--force]
chiyogami export-sheet <PROJECT> [--image UUID] [--columns N] --output <FILE.png> [--force]
chiyogami export-map <PROJECT> [--map UUID] --output <FILE.tmj> [--force]
```

- `--version`（`-V`）は `chiyogami 0.0.1` の形で版を、`--help` は使い方を標準出力に出す。この2つだけはJSONにしない。
- 終了コードは0が成功、1が処理の失敗、2が使い方の誤り。
- 標準出力は成功でも失敗でも1行のJSON 1件。`apply` と `export` の成功は、書いたファイルを `{"output":"hero.png"}` で、`export-sheet` の成功は `{"output":"walk.png","json":"walk.json"}` で、`export-map` の成功は `{"output":"town.tmj","images":["town.png","town-tiles-1.png"]}` で返す。`check` の成功は[機種のチェック](#機種のチェックreq-022)の結果で、注意があっても終了コードは0になる。失敗は[共通のエラー](#結果とエラー)で、`revision` は付かない。
- 人向けの文は標準エラーに出し、成功なら何も出さない。使い方の誤りはclapの表示に従い、標準出力は空になる。
- 標準出力に書けなければ（パイプの相手が先に閉じた場合など）、理由を標準エラーに出して1で終わる。呼び出し側に結果が届いていないため。出力ファイルは、このとき既に書かれている。
- プロジェクト名やパスに含まれる制御文字（C0、DEL、C1）は、標準出力でも標準エラーでも `\u001b` の形で書く。端末でそのまま表示しても、文字の消去やタイトルの変更などの命令として働かないようにするため。JSONとしての値は変わらない。
- 既存の出力先は `--force` がなければ拒否する。入力と同じファイルでも同じ。書き方は[保存の規則](file-format.md#mcpとcliの保存)に従う。
- `validate` はプロジェクトの名前と、画像ごとの内容を並べた `images` と、マップがあれば `maps` を返す。`get_project` と同じcoreの型 [`ProjectSummary`](editor-core.md#プロジェクトの要約req-015) を使う。
- `--image`、`--frame`、`--map` には `validate` が返したIDを指定する。省略の規則は[ツール](#対象の画像)と同じ。
- `export-sheet` は1つの画像の全コマを1枚のPNGに並べ、座標のJSONを隣に書く。1コマのプロジェクトでも使える。`--columns` を省くと[自動で配置](file-format.md#シートの配置と座標json)する。[出力先の検査と保存](file-format.md#cliとmcpの書き出し)では、どちらか片方でも既にあれば `--force` がない限り両方とも書かない。
- `export-map` はマップ1つを[Tiled形式のファイルと画像の組](file-format.md#マップの書き出しreq-021)で書く。1つでも既にあれば、`--force` がない限りどれも書かない。
- 触れる場所は呼び出した人の権限に従い、`--dir` は設けない。1コマのPNGを書き出せるのは画面とCLIだけで、独立MCPはシートとマップだけを書き出す。

`--patch -` は標準入力から読む。上限を超えても、入力が閉じるか次の塊が届くまでは拒否を返さずに待つ（既知の制限）。パッチは[1つの定義](#操作の定義は1つ)の操作を並べ、`op` にツールと同じ名前を書く。

```json
{"operations":[{"op":"add_layer","above":"e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4","id":"84a3ed87-a6c9-4b91-991f-aa967e1946c8"},{"op":"flood_fill","layer":"84a3ed87-a6c9-4b91-991f-aa967e1946c8","at":[0,0],"color":1}]}
```

操作は順に適用し、後の操作は前の結果を使える。足した層、コマ、画像、マップに続けて描くときは、パッチを書く側がUUIDを決めて `id`（`add_image` では `layer_id`・`frame_id` も、`add_map` では `layer_id` も）に渡し、後の操作で使う。`id` を省くと自動で付く。`delete_image` と `delete_map` に `discard_changes` は渡せない。結果は別のファイルに書き、上書きには `--force` が要るため。1つでも失敗したら出力ファイルを書かず、エラーに0から数えた番号 `operation` を加える。途中までの変更は、履歴で戻すのではなく、使い捨ての `Editor` ごと捨てる。

読み取りと適用は[core](editor-core.md#パッチreq-015)が行う。[パッチ全体の上限](requirements.md#p3の受入条件と上限)は、適用しながら訪問数を足して検査する。線・矩形・塗りつぶしは[描画の推定訪問数](editor-core.md#描画)、`set_pixels` は画素数、`set_tiles` は変えないマスも含むマスの数、塗った矩形は面積、`copy_region` は元と先の面積の和、`add_frame` は作った全層の画素数、`add_image` は画像の画素数、`add_map` はマップのマスの数とする。コマの削除・移動・表示時間、範囲、層とパレットの操作、画像とマップの改名・削除、タイルの大きさは件数だけを数える。

## 共同編集（P5）

ブラウザを状態の正本とし、つないだAIは、そのページで人がそのときできる編集だけを行う。条件は[要件](requirements.md#p5の受入条件と上限)に、選んだ理由は[決定事項](decisions.md#p5の決定事項)にある。

次の4段階で作り、すべて実装済み。

1. coreの共通化とWasmの入口（実装済み）
2. 画面と自動保存への反映（実装済み）
3. [ブリッジ](#ブリッジ実装済み)からの編集の転送と、`PageFailed`（実装済み）
4. [接続中のファイル操作](#接続中のファイル操作実装済み)（実装済み）

### 編集の入口（実装済み）

Wasmの `edit(ツールの名前, 引数のJSON, 開いている画像かマップのID)` が、編集、`apply_operations`、`undo`、`redo` を受ける。管理ページではIDを省く。解釈、検査、適用、成功の結果は、独立編集と同じ[coreの処理](editor-core.md#外からの編集req-014028)を使う。結果は読み取りの `read` と同じ `[isError, JSON]` の形で、失敗には今のrevisionを添える。開いている画像かマップのIDが今のプロジェクトにないときも、例外を投げず、`InvalidReference` を同じ形で返す。

- 引数は受け取ったJSONの文字のまま渡す。整数を `2.0` と書いた引数を、独立編集と同じく拒否するため。
- 描き直す範囲は `takeDirty`、選択中の色の新しい番号は `followColor` で、画面からの編集と同じように取り出す。`takeDirty` は、まとめた操作や複数回のUndoで変わった範囲をすべて含む。
- ページで編集できないものは `NotOpenInPage`、人が描いている間は `PreviewActive` で拒否する。

### 画面と自動保存への反映（実装済み）

ページでは、Autosaveの `edit(ツールの名前, 引数のJSON, 中止の合図)` が外からの編集を受け、Wasmの `edit` と同じ形の結果を返す。今どのページにいるかはAutosaveが持つので、呼び出し側は渡さない。

| ページの状態 | 扱い |
|---|---|
| プロジェクトがない、または待つ間にプロジェクトが替わった | 読み取りと同じ `NoProject` で拒否する |
| 管理ページで順番を待つ間に、接続が切れた | 適用せずに例外にする |
| 編集ページを開く途中、ほかのタブの鍵を待つ間 | `NotOpenInPage` で拒否し、開くまで待って読み直すよう示す。coreを通らないので、今のrevisionは付けない |
| 編集ページ | 開いている画像かマップに、待たずに適用する。描いたときと同じ記録を付け、同じ間隔で保存する |
| 管理ページ | 画面からの一覧の変更と同じ順番待ちに並ぶ。[最新の状態](file-format.md#複数のタブ)を取り込んでから適用し、保存を試みてから答える |

- 編集ページでは、ページの状態を調べてから適用し終えるまで、ほかの処理が入らない。離れる処理は、その前か後のどちらかになる。
- 管理ページでは、順番を待つ間や読み込む間に編集ページを開き始めることがあるので、適用の直前にもう一度調べる。適用した後に開き始めたときは、成功を返す。
- 最新の状態を取り込んだ結果revisionが進めば、`RevisionConflict` になる。取り込めなければ何も変えず、例外にする。保存先を使えない間と、読めない保存データの扱いを人が決めるまでの間も、最新かどうかを確かめられないので同じにする。画面からの変更は、その間もこれまでどおり手元に加える。これらの例外は、ブリッジが `PageFailed` にして返す。適用した後の保存だけが失敗したときは、画面からの編集と同じく手元に残し、画面に失敗を出して、成功を返す。
- 拒否されたときと、今と同じ画素を書くなど、何も変えずに成功したときは、画面には何も知らせない。revision、履歴、保存の状態も変わらない。

編集ページへは、`flushSync` で次の入力より前に反映する。後回しにすると、層が並べ替わった直後に押したとき、古い位置の層に描くため。`App` が一覧を読み直して渡し、編集ページが絵、縮小画、Undo・Redoの可否、[ゲーム機のチェック](requirements.md#p4の受入条件と上限)を新しくする。

- 層とコマはIDで追い、なくなったら前の、残っているうちで最も近いもの、それもなければ先頭に移る。層の「前」は1つ下を指す。1回で何枚消えても同じ。
- 色は `followColor` で追い、選んでいた色そのものがなくなったら次の色、最後の色だったなら残った最後の色に移る。
- 範囲は名前で追い、その名前がなくなったら選択を外す。同じ数だけ増減すると、位置では別の範囲と見分けられないため。人の改名とそのUndo・Redoは、これまでどおり位置で追う。
- 再生中なら、変更があった（revisionが進んだ）ときだけ、止めてから編集しているコマを出す。拒否された編集と、何も変えずに成功した編集では、再生を続ける。
- 囲んだだけの範囲は残す。選択中のコマが変わったときは外す。
- 開いているダイアログは残す。ただし、Edit colorは選んでいた色そのものがなくなったら（`keepsColor` で見分ける）、Edit rangeは選んでいた範囲の名前がなくなったら閉じる。残すと別のものを変えるため。前の色が消えて番号がずれただけなら閉じない。表示時間のダイアログは、コマか範囲の並びが変わると、入力を捨てて選択中のコマで開き直す。欄が位置で選ぶため、残すと別のコマの時間を変えるため。

### 接続中のファイル操作（実装済み）

接続中の `create_project`・`open_project`・`save_project`・`export_sheet`・`export_map` は、ファイルをchiyogami-mcpが、プロジェクトの正本をページが受け持つ。`--dir` の範囲、上書きの条件、出力は独立編集と同じ処理を使うので、同じプロジェクトなら同じファイルになる。

そのために、ページのブリッジだけが受ける2つの内部の呼び出しがある。chiyogami-mcpのツールの一覧にもWebMCPにも出さないので、AIは直接呼べない。

| 呼び出し | 引数 | ページの扱い |
|---|---|---|
| `give_project` | `expected_revision` | そのrevisionの、確定済みのプロジェクトのJSONを返す。描いている線と浮いた内容は入らない。編集ページでも答える。最新の状態を確かめられなければ失敗にする。プロジェクトがなければ `NoProject`、revisionが違えば `RevisionConflict` |
| `replace_project` | `project`（JSONの文字）、`expected_revision`（省略可） | プロジェクトを置き換えて保存し、画面に出してから `get_project` と同じ形で答える。履歴は新しいプロジェクトのものになる |

- 保存と書き出しは、引数と `--dir` の指定を先に調べ、`give_project` で受け取ったJSONを書く。編集ページでも行える。ほかの画像とマップは、`get_project` と同じく、編集ページを開いた時に取り込んだ内容になる（既知の制限）。管理ページでは、置き換えと同じ順番待ちに並び、ほかのタブが保存した最新の状態を取り込んでからrevisionを調べるので、最新のものになる。ブラウザの保存先を使えない間は、ページにある内容が唯一のものなので、それを渡す。
- 作成と開くは、chiyogami-mcpがプロジェクトを用意してから `replace_project` で渡す。編集ページを開いている間と開く途中は `NotOpenInPage` で拒否し、一覧へ戻ってもらうよう示す。
- 置き換えると、前のプロジェクトのダイアログ（Add Image、Add Map、Import PNG、プロジェクトの Rename、置き換えの確認）は閉じる。順番を待っていた人の操作は、押したときのプロジェクトのIDと違えば「another project was saved in the place of this one」と示して断り、新しいプロジェクトには加えない。名前を入力中の New… は、前のプロジェクトのものではないので残す。同じIDのプロジェクトを開き直したときは、同じプロジェクトとみなす。
- 2つの呼び出しの引数は、ページが先に調べる。オブジェクトでないもの、表にない項目、文字でない値、必須の項目の不足は、何もせずに失敗にする。綴りの違う `expected_revision` を省略とみなして、未保存の内容を消さないため。
- 答えは、chiyogami-mcpが形を調べてから使う。テキスト1件と `isError` があり、`give_project` の成功はプロジェクトのJSON、`replace_project` の成功は渡したものと同じ名前、revision、画像の一覧、Undo・Redoの可否、拒否は `error` と `message`（`RevisionConflict` ではrevisionも）を持つこと。違えば `PageFailed` とし、覚えているファイルとrevisionは変えない。
- 置き換えは、管理ページでの編集と同じ順番待ちに並ぶ。ほかのタブが保存した最新の状態を取り込んでからrevisionを調べ、同じトランザクションで保存する。最新かどうかを確かめられない間は、管理ページでの編集と同じく拒否する。置き換えた後の保存だけが失敗したときは、画面に失敗を出して成功を返す。
- 空の画面では、ほかのタブが先に保存したプロジェクトがあれば、置き換えずにそれを開いて拒否する。

chiyogami-mcpは、ページについて、最後に開くか保存したプロジェクトのID、その時のrevision、ファイルを1組だけ覚える。接続が切れても残す。chiyogami-mcp自身が開いているプロジェクトとは別に持ち、そちらは接続中のファイル操作で変わらない。

- `save_project` の `path` は、覚えたプロジェクトとIDが同じなら省ける。人が別のプロジェクトに置き換えていれば `InvalidInput` で求める。
- 作成と開くは、覚えたrevisionを `expected_revision` として渡し、違えば `UnsavedChanges` で拒否する。`discard_changes: true` なら渡さない。一度も保存も開きもしていないプロジェクトも、未保存とみなす。再読み込みでrevisionの前半が変わるため、その後は変更がなくても未保存とみなす。もう一度 `save_project` を呼べば通る。
- 書き出しは保存とみなさない。

最も大きいプロジェクト（16 MiB）も1つのメッセージで送れるよう、chiyogami-mcpは、受け取る1つのメッセージとフレームの上限を、その2倍に封筒の分（64 KiB）を足した大きさにする。JSONを文字列として包むと、最大で2倍になるため。[往復を計測した結果](testing.md#接続中の最大級のファイル操作の計測2026-12-31)は、待ち時間の30秒に十分収まる。
