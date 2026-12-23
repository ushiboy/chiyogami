# Rustコア設計

## モジュール案
model / pixel / animation / tileset / tilemap / palette / profile / render / command / history / codec。

## API方針
```rust
// 概念的なAPI。型の詳細は実装時に確定する。
impl Editor {
    pub fn apply(&mut self, cmd: Command, expected_revision: Option<u64>)
        -> Result<ChangeSet, EditorError> { todo!() }
    pub fn undo(&mut self) -> Result<ChangeSet, EditorError> { todo!() }
    pub fn redo(&mut self) -> Result<ChangeSet, EditorError> { todo!() }
    pub fn validate(&self) -> Vec<Diagnostic> { todo!() }
}
```

描画コマンド：点、線（整数座標）、矩形、塗りつぶし（4近傍を初期値）、消しゴム、領域コピー、反転、回転、一括パッチ。レイヤー、フレーム、パレット、タイル、マップの構造操作もコマンド化する。

## トランザクションと履歴
変更前に対象ID、範囲、色、ロック、revisionを検証。バッチは全成功または全失敗。成功時のみrevisionを増加させ、変更領域と対象IDを返す。Undo/Redoもrevisionを増加させる。新規編集でRedoを破棄する。ドラッグ1回、AIのバッチ1回を履歴1単位とする。履歴は差分を基本とし、構造操作は必要に応じスナップショットを使用する。履歴上限は計測後決定。

## レンダリング
レイヤー順に合成してRGBAを返す。透明ピクセルは下層を表示する。マップはタイル参照を解決して描画する。プレビューは領域と整数倍率を指定可能にする。選択枠やグリッド等はUI側で描画し、出力に含めない。

実装済み（P0）：単一celの変換 `cel_to_rgba(pixels, palette) -> Option<Vec<u8>>` と、それをRGBA PNGにする `cel_to_png(width, pixels, palette) -> Option<Vec<u8>>`（codecモジュール） のみ。レイヤー合成、領域、倍率は未実装。

## エラー
InvalidArgument / NotFound / Locked / ConstraintViolation / RevisionConflict / ResourceLimit / UnsupportedFormat。エラー時に状態と履歴を変更しない。外部入力でpanicしない。

P0の `cel_to_rgba` と `cel_to_png` はエラー種別を持たず `None` を返し、wasmとMCPがそれぞれメッセージを付けている。エラー型はP1で上記の種別として入れ、各アダプターのメッセージはそこへ寄せる。
