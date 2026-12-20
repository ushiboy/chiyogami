# データモデル

## 論理モデル（提案）
| 型 | 主な属性 |
|---|---|
| Project | schema_version, id, name, profile, palettes, images, tilesets, maps |
| Palette | id, colors (RGBA) |
| Image | id, kind, width, height, palette_id, layers, frames |
| Layer | id, name, visible, locked |
| Frame | id, duration_ms, cels |
| Cel | layer_id, pixels (u8配列) |
| Tileset | id, image_id, tile_width, tile_height, tiles |
| Tile | id, source_rect |
| Tilemap | id, width, height, tile_width, tile_height, layers |
| MapLayer | id, name, visible, locked, cells |
| TileRef | tileset_id, tile_id, flip_x, flip_y, rotation |

ピクセルは行優先、左上原点。パレット番号0を透明に予約する案を採用候補とする。最大256エントリ（透明を含む）。マップの空セルはnullとし、タイルID 0と区別する。IDは安定した識別子とし、配列の並べ替えで参照が壊れないようにする。

## 不変条件
- 幅・高さは正、積のオーバーフローと上限を検査する。
- celの長さは幅×高さ。パレット外インデックスは禁止。
- フレーム内のcelはレイヤーごとに最大1つ。欠落は透明として扱う。
- タイル参照は存在するタイルを指す。参照中の削除は拒否または明示的置換。
- マップのタイルサイズは参照先と一致させる。90度回転は正方形タイルに限定する初期案。

## プロファイル
| プロファイル | 初期制約の目安 |
|---|---|
| Custom | 1〜256色、任意タイルサイズ（上限内） |
| GB | 4階調、8×8 |
| GBC | RGB555、4色パレット、8×8 |
| SNES | RGB555、2/4/8bppの選択、8×8 |
| Mega Drive | RGB333、16色パレット、8×8 |
| NES | 固定色候補、4エントリのサブパレット、8×8 |

上記は簡易制作プロファイルであり、実機の背景・スプライト別透明色、パレットバンク、VRAM、描画モード等の完全な再現ではない。初期は単一画像パレットを扱い、複数サブパレットの厳密検証は拡張する。プロファイル変更は非破壊検証を先に行い、減色等は明示的な編集コマンドとする。
