use std::str::FromStr;

use editor_core::{
    Block, CelPosition, ColorChange, Direction, Edit, EditAnswer, EditCall, EditScope, Edited, Editor, EditorError, FrameEdit, Image, LayerEdit, MapEdit,
    MapExport, NewFrame, NewImage, NewMap, Operation, PngPalette, Project, READ_TOOLS, Read, Reading, Rect, Refusal, Region, Rejection, Sheet, SheetLayout,
    Target, TargetId, Tilemap, Tool, Transform, parse_call, refused_tiles, take_revision,
};
use js_sys::Error;
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// A JSON array of the tools [`WasmEditor::read`] answers, as MCP lists them.
#[wasm_bindgen(js_name = readTools)]
pub fn read_tools() -> String {
    READ_TOOLS.into()
}

/// Answers a call as [`WasmEditor::read`] does when no project is open, or gives `undefined` if the tool needs one.
#[wasm_bindgen(js_name = readWithoutProject, unchecked_return_type = "[isError: boolean, text: string] | undefined")]
pub fn read_without_project(tool: &str, input: &str) -> Result<Option<js_sys::Array>, JsError> {
    let reading = match parse_read(tool, input) {
        Ok(read) => read.without_project().map(Ok),
        Err(reason) => (tool == "get_console").then_some(Err(reason)),
    };
    reading.map(|reading| read_answer(reading, None)).transpose()
}

#[wasm_bindgen]
pub struct PngImport {
    project: Project,
    palette: PngPalette,
}
#[wasm_bindgen]
impl PngImport {
    pub fn change(&self) -> String {
        match self.palette {
            PngPalette::Created => "Colors in order of first appearance, with transparency at 0.".into(),
            PngPalette::Kept => "Palette indices unchanged.".into(),
            PngPalette::Moved(i) => format!("Moved index {i} to 0. Earlier indices shift by +1."),
            PngPalette::Shifted => "Inserted transparency at 0. All indices shift by +1.".into(),
            PngPalette::Removed(i, _) => format!("Inserted transparency at 0. Indices below {i} shift by +1. Removed unused index {i}"),
        }
    }
    pub fn removed(&self) -> Option<String> {
        if let PngPalette::Removed(_, [r, g, b, a]) = self.palette { Some(format!("#{r:02X}{g:02X}{b:02X}{a:02X}")) } else { None }
    }
    #[wasm_bindgen(js_name=intoEditor)]
    pub fn into_editor(self) -> WasmEditor {
        WasmEditor::from(self.project)
    }
}
/// `image` is one of [`WasmEditor::images`] and says which image to read or edit, `map` is one of [`WasmEditor::maps`], and `item` either. A frame ID says it
/// by itself, and what goes on with the stroke or with what floats, undoes or redoes stays with the image or the map it began in.
#[wasm_bindgen]
pub struct WasmEditor {
    editor: Editor,
    clipboard: Option<(TargetId, Clip)>,
    color_changes: Vec<ColorChange>,
}

#[wasm_bindgen]
impl WasmEditor {
    #[wasm_bindgen(constructor)]
    pub fn new(name: &str) -> Result<Self, Error> {
        Project::new(name).map(Self::from).map_err(error)
    }

    /// Answers a call to one of [`read_tools`] from the committed project, without what is being drawn or floats.
    /// `input` is the JSON object of its arguments. `text` is the JSON answer, or the JSON refusal when `isError`.
    #[wasm_bindgen(unchecked_return_type = "[isError: boolean, text: string, png?: Uint8Array]")]
    pub fn read(&self, tool: &str, input: &str) -> Result<js_sys::Array, JsError> {
        read_answer(parse_read(tool, input).and_then(|read| self.editor.read(read)), Some(self.editor.revision_token()))
    }

    /// Applies a call to a tool of the MCP server that edits, undoes or redoes, or refuses it and changes nothing. `item` is the image or the map the page
    /// shows, whose contents alone may change, or nothing where the page shows the list, which alone may change then. `input` and `text` are as for
    /// [`WasmEditor::read`]; pass `input` as it was received, since `JSON.parse` makes 2 of 2.0, which is refused. What was drawn is found with
    /// [`WasmEditor::take_dirty`], and where the colors went with [`WasmEditor::follow_color`].
    #[wasm_bindgen(unchecked_return_type = "[isError: boolean, text: string]")]
    pub fn edit(&mut self, tool: &str, input: &str, item: Option<String>) -> Result<js_sys::Array, JsError> {
        let edited = self.edit_shown(tool, input, item.as_deref());
        answer(&edited, Some(self.editor.revision_token()))
    }

    /// The JSON refusal of a call that expects `revision`, or nothing if that is the current one.
    #[wasm_bindgen(js_name=refusalAt)]
    pub fn refusal_at(&self, revision: &str) -> Result<Option<String>, JsError> {
        let refusal = |reason: EditorError| serde_json::to_string(&Refusal { reason: Rejection::from(reason), revision: Some(self.editor.revision_token()) });
        Ok(self.editor.expect_revision(revision).err().map(refusal).transpose()?)
    }

    pub fn name(&self) -> String {
        self.editor.project().name().to_owned()
    }
    /// The IDs of the images, in the order they are saved.
    pub fn images(&self) -> Vec<String> {
        self.editor.project().images().iter().map(|image| image.id().to_string()).collect()
    }
    /// Adds an image as the last of [`WasmEditor::images`]. This and the changes to the list below cannot be undone, and clear the history.
    #[wasm_bindgen(js_name=addImage)]
    pub fn add_image(&mut self, name: &str, width: f64, height: f64, palette: &js_sys::Uint8Array) -> Result<(), Error> {
        let (width, height, colors) = (integer(width)?, integer(height)?, &colors(palette)?);
        self.editor.add_image(NewImage { name, width, height, colors, id: None, layer: None, frame: None }).map(|_| ()).map_err(error)
    }
    /// Adds a copy of the first image of another project, such as an imported PNG, as [`WasmEditor::add_image`] does.
    #[wasm_bindgen(js_name=addFirstImageOf)]
    pub fn add_first_image_of(&mut self, other: &Self) -> Result<(), Error> {
        let image = other.editor.project().images().first().ok_or_else(|| error(EditorError::InvalidReference))?.clone();
        self.editor.add_drawn_image(image).map(|_| ()).map_err(error)
    }
    /// The IDs of the maps, in the order they are saved.
    pub fn maps(&self) -> Vec<String> {
        self.editor.project().maps().iter().map(|map| map.id().to_string()).collect()
    }
    /// Adds an empty map as the last of [`WasmEditor::maps`], as [`WasmEditor::add_image`] does. The size is in tiles, and that of a tile in pixels.
    #[wasm_bindgen(js_name=addMap)]
    pub fn add_map(&mut self, name: &str, width: f64, height: f64, tile_width: f64, tile_height: f64) -> Result<(), Error> {
        let (width, height, tile_size) = (integer(width)?, integer(height)?, (integer(tile_width)?, integer(tile_height)?));
        self.editor.add_map(NewMap { name, width, height, tile_size, id: None, layer: None }).map(|_| ()).map_err(error)
    }
    /// `[width, height, tile width, tile height]`, the first two in tiles and the others in pixels.
    #[wasm_bindgen(js_name=mapSize)]
    pub fn map_size(&self, map: &str) -> Result<Vec<u32>, Error> {
        let map = &self.editor.project().maps()[self.map_index(map)?];
        let (Rect { width, height, .. }, (tile_width, tile_height)) = (map.rect(), map.tile_size());
        Ok(vec![width, height, tile_width, tile_height])
    }
    /// Throws the reason why [`WasmEditor::add_map`] would refuse these sizes.
    #[wasm_bindgen(js_name=checkMapSize)]
    pub fn check_map_size(width: f64, height: f64, tile_width: f64, tile_height: f64) -> Result<(), Error> {
        Tilemap::check_size((integer(width)?, integer(height)?), (integer(tile_width)?, integer(tile_height)?)).map_err(error)
    }
    /// The picture of an area in tiles, with what is being placed.
    #[wasm_bindgen(js_name=mapRgba)]
    pub fn map_rgba(&self, map: &str, x: f64, y: f64, width: f64, height: f64) -> Result<Vec<u8>, Error> {
        self.editor.map_rgba(self.map_index(map)?, rect(x, y, width, height)?).map_err(error)
    }
    /// The files the map is exported as: its picture, the pictures of the images whose tiles are on it, and the map. `images` are the IDs of those images, and
    /// `stem` is what the names begin with.
    #[wasm_bindgen(js_name=mapFileNames, unchecked_return_type = "[names: string[], images: string[]]")]
    pub fn map_file_names(&self, map: &str, stem: &str) -> Result<js_sys::Array, Error> {
        let export = self.map_export(map)?;
        let list = |texts: Vec<String>| texts.into_iter().map(JsValue::from).collect::<js_sys::Array>();
        Ok(js_sys::Array::of2(&list(export.file_names(stem)), &list(export.images().map(|image| image.id().to_string()).collect())))
    }
    /// The files of [`WasmEditor::map_file_names`] with their contents.
    #[wasm_bindgen(js_name=mapFiles, unchecked_return_type = "[name: string, contents: Uint8Array<ArrayBuffer>][]")]
    pub fn map_files(&self, map: &str, stem: &str) -> Result<js_sys::Array, Error> {
        let export = self.map_export(map)?;
        let contents = export.contents(stem).map_err(error)?;
        let named = export.file_names(stem).into_iter().zip(contents);
        Ok(named.map(|(name, contents)| js_sys::Array::of2(&name.into(), &js_sys::Uint8Array::from(contents.as_slice()))).collect())
    }
    /// `[first number, width, height]` of the tiles an image is cut into, or nothing.
    pub fn tiles(&self, image: &str) -> Result<Vec<u32>, Error> {
        Ok(self.image(image)?.tiles().map_or_else(Vec::new, |tiles| vec![tiles.first, tiles.width, tiles.height]))
    }
    /// `[columns, rows]` that tiles of this size in pixels would make of an image.
    #[wasm_bindgen(js_name=tileGrid)]
    pub fn tile_grid(&self, image: &str, width: f64, height: f64) -> Result<Vec<u32>, Error> {
        let size = (integer(width)?, integer(height)?);
        self.editor.project().tile_grid(self.image_index(image)?, size).map(|(columns, rows)| vec![columns, rows]).map_err(error)
    }
    /// Cuts an image into tiles of this size in pixels, or without a size makes it no tiles.
    #[wasm_bindgen(js_name=setTileSize)]
    pub fn set_tile_size(&mut self, image: &str, width: Option<f64>, height: Option<f64>) -> Result<(), Error> {
        let size = width.zip(height).map(|(width, height)| Ok::<_, Error>((integer(width)?, integer(height)?))).transpose()?;
        self.editor.set_tile_size(self.image_index(image)?, size).map(|_| ()).map_err(error)
    }
    #[wasm_bindgen(js_name=itemName)]
    pub fn item_name(&self, item: &str) -> Result<String, Error> {
        let project = self.editor.project();
        let name = match self.target(item)? {
            Target::Image(index) => project.images()[index].name(),
            Target::Map(index) => project.maps()[index].name(),
        };
        Ok(name.to_owned())
    }
    #[wasm_bindgen(js_name=projectId)]
    pub fn project_id(&self) -> String {
        self.editor.project().id().to_string()
    }
    #[wasm_bindgen(js_name=renameProject)]
    pub fn rename_project(&mut self, name: &str) -> Result<(), Error> {
        self.editor.rename_project(name).map(|_| ()).map_err(error)
    }
    #[wasm_bindgen(js_name=renameItem)]
    pub fn rename_item(&mut self, item: &str, name: &str) -> Result<(), Error> {
        let renamed = match self.target(item)? {
            Target::Image(index) => self.editor.rename_image(index, name),
            Target::Map(index) => self.editor.rename_map(index, name),
        };
        renamed.map(|_| ()).map_err(error)
    }
    #[wasm_bindgen(js_name=checkDeletion)]
    pub fn check_deletion(&self, item: &str) -> Result<(), Error> {
        let checked = match self.target(item)? {
            Target::Image(index) => self.editor.check_image_deletion(index),
            Target::Map(index) => self.editor.check_map_deletion(index),
        };
        checked.map_err(error)
    }
    #[wasm_bindgen(js_name=deleteItem)]
    pub fn delete_item(&mut self, item: &str) -> Result<(), Error> {
        let deleted = match self.target(item)? {
            Target::Image(index) => self.editor.delete_image(index),
            Target::Map(index) => self.editor.delete_map(index),
        };
        deleted.map(|_| ()).map_err(error)
    }
    pub fn width(&self, image: &str) -> Result<u32, Error> {
        self.image(image).map(Image::width)
    }
    pub fn height(&self, image: &str) -> Result<u32, Error> {
        self.image(image).map(Image::height)
    }
    pub fn png(&self, image: &str, frame: f64) -> Result<Vec<u8>, Error> {
        self.image(image)?.to_png(integer(frame)?).map_err(error)
    }

    pub fn json(&self) -> Result<Vec<u8>, Error> {
        self.editor.project().to_json().map(String::into_bytes).map_err(error)
    }

    /// `[columns, rows, width, height]` of every frame on one sheet. Without `columns`, here and in the functions below, the core chooses them.
    #[wasm_bindgen(js_name=sheetLayout)]
    pub fn sheet_layout(&self, image: &str, columns: Option<f64>) -> Result<Vec<u32>, Error> {
        let SheetLayout { columns, rows, width, height, .. } = self.sheet(image, columns)?.layout();
        Ok(vec![columns, rows, width, height])
    }

    #[wasm_bindgen(js_name=sheetRgba)]
    pub fn sheet_rgba(&self, image: &str, columns: Option<f64>) -> Result<Vec<u8>, Error> {
        self.sheet(image, columns)?.rgba().map_err(error)
    }

    /// `png_name` is the file name the coordinates give for the PNG.
    #[wasm_bindgen(js_name=sheetFiles, unchecked_return_type = "[png: Uint8Array<ArrayBuffer>, json: string]")]
    pub fn sheet_files(&self, image: &str, columns: Option<f64>, png_name: &str) -> Result<js_sys::Array, Error> {
        let sheet = self.sheet(image, columns)?;
        let png = sheet.to_png().map_err(error)?;
        let json = sheet.to_json(png_name).map_err(error)?;
        Ok(js_sys::Array::of2(&js_sys::Uint8Array::from(png.as_slice()), &json.into()))
    }

    #[wasm_bindgen(js_name=checkPngSize)]
    pub fn check_png_size(bytes: f64) -> Result<(), Error> {
        if bytes > f64::from(u32::MAX) {
            return Err(error(EditorError::PngTooLarge));
        }
        Project::check_png_size_bytes(integer(bytes)?).map_err(error)
    }
    #[wasm_bindgen(js_name=importPng)]
    pub fn import_png(name: &str, bytes: &js_sys::Uint8Array) -> Result<PngImport, Error> {
        Project::check_png_size_bytes(bytes.length() as usize).map_err(error)?;
        let (project, palette) = Project::from_png(name, &bytes.to_vec()).map_err(error)?;
        Ok(PngImport { project, palette })
    }
    #[wasm_bindgen(js_name=checkJsonSize)]
    pub fn check_json_size(bytes: f64) -> Result<(), Error> {
        Project::check_json_size_bytes(integer(bytes)?).map_err(error)
    }

    #[wasm_bindgen(js_name=openJson)]
    pub fn open_json(bytes: &js_sys::Uint8Array) -> Result<Self, Error> {
        project(bytes).map(Self::from)
    }

    /// Opens another saved state of this project, with the contents of `items` as they are committed here and everything else as it was saved. Refuses an
    /// item that is not saved there, and a map whose tiles are not. Without `items` it opens any project.
    #[wasm_bindgen(js_name=openWith)]
    pub fn open_with(&self, saved: &js_sys::Uint8Array, items: Vec<String>) -> Result<Self, Error> {
        self.merged(saved, items).map(Self::from)
    }

    /// Takes in that state here instead, and keeps the undos, the redos, what was copied and the preview in progress of a map among `items`, unless a tile they
    /// may use changed there. Nothing changes when it is refused.
    #[wasm_bindgen(js_name=takeSaved)]
    pub fn take_saved(&mut self, saved: &js_sys::Uint8Array, items: Vec<String>) -> Result<(), Error> {
        let project = self.merged(saved, items)?;
        if !self.editor.renew(project) {
            self.clipboard = None;
        }
        Ok(())
    }

    /// `bounds` is `[x, y, width, height]` in the pixels of an image or the cells of a map. `frame`, here and in [`WasmEditor::paste`], is required
    /// for an image and ignored for a map.
    pub fn selection(&mut self, item: &str, frame: Option<f64>, layer: f64, action: &str, bounds: &[f64]) -> Result<(), Error> {
        let surface = self.surface(item, frame, layer)?;
        let &[x, y, width, height] = bounds else { return Err(error(EditorError::InvalidDimensions)) };
        let source = rect(x, y, width, height)?;
        let copy = |editor: &Editor| surface.copy(editor.project(), source).map_err(error);
        match action {
            "clear" => surface.clear(&mut self.editor, source).map_err(error)?,
            "float" => {
                let clip = copy(&self.editor)?;
                surface.float(&mut self.editor, &clip, (source.x as i32, source.y as i32), Some(source)).map_err(error)?;
            }
            "copy" | "cut" => {
                let clip = copy(&self.editor)?;
                if action == "cut" {
                    surface.clear(&mut self.editor, source).map_err(error)?;
                }
                self.clipboard = Some((self.target(item)?.id(self.editor.project()), clip));
            }
            _ => return Err(Error::new("unknown selection action")),
        }
        Ok(())
    }

    /// `[width, height]` of what [`WasmEditor::paste`] would float in this image or map, or nothing.
    #[wasm_bindgen(js_name=copySize)]
    pub fn copy_size(&self, item: &str) -> Result<Vec<u32>, Error> {
        Ok(match self.copied(item)? {
            Some(Clip::Pixels(block)) => vec![block.width(), block.height()],
            Some(Clip::Tiles(block)) => vec![block.width(), block.height()],
            None => Vec::new(),
        })
    }

    /// Floats what was last copied or cut, which must have come from the same image or map.
    pub fn paste(&mut self, item: &str, frame: Option<f64>, layer: f64, x: f64, y: f64) -> Result<(), Error> {
        let surface = self.surface(item, frame, layer)?;
        let clip = self.copied(item)?.cloned().ok_or_else(|| error(EditorError::InvalidReference))?;
        surface.float(&mut self.editor, &clip, (integer(x)?, integer(y)?), None).map_err(error)
    }

    #[wasm_bindgen(js_name=isFloating)]
    pub fn is_floating(&self) -> bool {
        self.editor.floating().is_some()
    }

    #[wasm_bindgen(js_name=moveTo)]
    pub fn move_to(&mut self, x: f64, y: f64) -> Result<(), Error> {
        self.editor.move_to((integer(x)?, integer(y)?)).map_err(error)
    }

    pub fn bounds(&self) -> Result<Vec<i32>, Error> {
        let ((x, y), (width, height)) = self.editor.floating().ok_or_else(|| error(EditorError::InvalidReference))?;
        Ok(vec![x, y, width as i32, height as i32])
    }

    pub fn transform(&mut self, op: &str) -> Result<(), Error> {
        let op = match op {
            "flipX" => Transform::FlipX,
            "flipY" => Transform::FlipY,
            "rotateRight" => Transform::RotateRight,
            _ => return Err(Error::new("unknown transform")),
        };
        self.editor.transform(op).map_err(error)
    }

    /// What the console, named as [`read_tools`] names it, could not show in a committed frame. Gives every crowded tile, unlike `check_console` of [`WasmEditor::read`].
    #[wasm_bindgen(
        js_name=checkConsole,
        unchecked_return_type = "{ tile_limit: number; image_colors?: { used: number; limit: number }; wrong_colors: { color: string; nearest: string }[]; more_colors: number; crowded_tiles: { x: number; y: number; width: number; height: number; colors: number }[] }"
    )]
    pub fn check_console(&self, image: &str, frame: f64, console: &str) -> Result<JsValue, JsValue> {
        let notices = self.image(image)?.check_console(console.parse().map_err(error)?, [integer(frame)?]).map_err(error)?;
        js_sys::JSON::parse(&serde_json::to_string(&notices).map_err(error)?)
    }

    pub fn pick(&self, image: &str, frame: f64, x: f64, y: f64) -> Result<u8, Error> {
        self.image(image)?.pick(integer(frame)?, (integer(x)?, integer(y)?)).map_err(error)
    }

    /// `[position in WasmEditor.images, column, row]` of the tile seen on a cell of a map, or nothing for an empty one.
    #[wasm_bindgen(js_name=pickTile)]
    pub fn pick_tile(&self, map: &str, x: f64, y: f64) -> Result<Vec<u32>, Error> {
        let picked = self.editor.project().pick_tile(self.map_index(map)?, (integer(x)?, integer(y)?)).map_err(error)?;
        Ok(picked.map_or_else(Vec::new, |(image_index, column, row)| vec![image_index as u32, column, row]))
    }

    pub fn colors(&self, image: &str) -> Result<Vec<u8>, Error> {
        Ok(self.image(image)?.colors().as_flattened().to_vec())
    }

    #[wasm_bindgen(js_name=setColor)]
    pub fn set_color(&mut self, image: &str, index: f64, r: f64, g: f64, b: f64, a: f64) -> Result<(), Error> {
        self.apply(image, Edit::SetColor(integer(index)?, rgba(r, g, b, a)?))
    }

    #[wasm_bindgen(js_name=appendColor)]
    pub fn append_color(&mut self, image: &str, r: f64, g: f64, b: f64, a: f64) -> Result<(), Error> {
        self.apply(image, Edit::AppendColor(rgba(r, g, b, a)?))
    }

    /// This, [`WasmEditor::append_color`], [`WasmEditor::undo`] and [`WasmEditor::redo`] forget what was copied from the image when a color comes in or goes
    /// at a number the copy uses, or at an earlier one.
    #[wasm_bindgen(js_name=deleteColor)]
    pub fn delete_color(&mut self, image: &str, index: f64) -> Result<(), Error> {
        let id = parse_id(image)?;
        let change = Operation::DeleteColor { image: Some(id), index: integer(index)? }.apply(&mut self.editor).map_err(error)?;
        self.follow_colors(Some(TargetId::Image(id)), change.color_change);
        Ok(())
    }

    /// The number that the last edit of the palette, [`WasmEditor::edit`], [`WasmEditor::undo`] or [`WasmEditor::redo`] gave to a color, however many times that
    /// one call moved it. Call it right after that one, since the next replaces the answer. A color that is gone gives the number of the one after it, which is
    /// outside the palette when it was the last.
    #[wasm_bindgen(js_name=followColor)]
    pub fn follow_color(&self, color: u8) -> u8 {
        self.color_changes.iter().fold(color, |color, change| change.follow(color))
    }

    /// Whether the color whose new number [`WasmEditor::follow_color`] gives is still that color, and not the one after a color that is gone.
    #[wasm_bindgen(js_name=keepsColor)]
    pub fn keeps_color(&self, color: u8) -> bool {
        self.color_changes.iter().try_fold(color, |color, &change| (change != ColorChange::Removed(color)).then(|| change.follow(color))).is_some()
    }

    pub fn frames(&self, image: &str) -> Result<Vec<String>, Error> {
        Ok(self.image(image)?.frame_ids().map(|id| id.to_string()).collect())
    }

    /// Milliseconds of each frame, in the order of [`Self::frames`].
    pub fn durations(&self, image: &str) -> Result<Vec<u32>, Error> {
        Ok(self.image(image)?.durations_ms().collect())
    }

    /// The index in [`Self::frames`] of the one shown `elapsed_ms` after playback of the named range, or of every frame, began.
    #[wasm_bindgen(js_name=frameAt)]
    pub fn frame_at(&self, image: &str, range: Option<String>, elapsed_ms: f64) -> Result<usize, Error> {
        self.image(image)?.frame_at(range.as_deref(), elapsed_ms as u64).map_err(error)
    }

    pub fn layers(&self, item: &str) -> Result<String, Error> {
        serde_json::to_string(self.target(item)?.layers(self.editor.project())).map_err(error)
    }

    pub fn ranges(&self, image: &str) -> Result<String, Error> {
        serde_json::to_string(self.image(image)?.ranges()).map_err(error)
    }

    pub fn rename(&mut self, item: &str, index: f64, name: &str) -> Result<(), Error> {
        self.editor.edit_layer(self.target(item)?, integer(index)?, LayerEdit::Rename(name)).map(|_| ()).map_err(error)
    }

    pub fn layer(&mut self, item: &str, index: f64, action: &str) -> Result<(), Error> {
        let index: usize = integer(index)?;
        let target = self.target(item)?;
        let layer = target.layers(self.editor.project()).get(index).ok_or_else(|| error(EditorError::InvalidReference))?;
        let edit = match action {
            "up" => LayerEdit::Reorder(index + 1),
            "down" => LayerEdit::Reorder(index.checked_sub(1).ok_or_else(|| error(EditorError::InvalidReference))?),
            "delete" => LayerEdit::Delete,
            "add" => LayerEdit::AddAbove { id: None, name: None },
            "lock" => LayerEdit::Locked(!layer.locked),
            "visibility" => LayerEdit::Visible(!layer.visible),
            _ => return Err(Error::new("unknown layer action")),
        };
        self.editor.edit_layer(target, index, edit).map(|_| ()).map_err(error)
    }

    pub fn frame(&mut self, id: &str, action: &str) -> Result<(), Error> {
        let (image_index, position) = self.editor.project().frame_position(None, Some(parse_id(id)?)).map_err(error)?;
        let edit = match action {
            "addFrame" => FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty },
            "duplicateFrame" => FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Copy },
            "duplicateFlippedFrame" => FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::FlippedCopy },
            "deleteFrame" => FrameEdit::Delete,
            "moveFrameLeft" => FrameEdit::Reorder(position.checked_sub(1).ok_or_else(|| error(EditorError::InvalidReference))?),
            "moveFrameRight" => FrameEdit::Reorder(position + 1),
            _ => return Err(Error::new("unknown frame action")),
        };
        self.editor.apply_with_reason(image_index, Edit::Frame(position, edit)).map(|_| ()).map_err(error)
    }

    /// Gives every frame between two of an image the same time. `from` and `to` are their IDs, both included.
    #[wasm_bindgen(js_name=setDuration)]
    pub fn set_duration(&mut self, from: &str, to: &str, duration_ms: f64) -> Result<(), Error> {
        let (image_index, first, through) = self.editor.project().frame_span(parse_id(from)?, parse_id(to)?).map_err(error)?;
        let edit = FrameEdit::Duration { through, duration_ms: integer(duration_ms).unwrap_or_default() };
        self.editor.apply_with_reason(image_index, Edit::Frame(first, edit)).map(|_| ()).map_err(error)
    }

    /// Changes the range now named `previous_name`, or adds one without it. `from` and `to` are IDs of frames, both included.
    #[wasm_bindgen(js_name=setRange)]
    pub fn set_range(&mut self, previous_name: Option<String>, name: &str, from: &str, to: &str) -> Result<(), Error> {
        let operation = Operation::SetRange { name: name.into(), from: parse_id(from)?, to: parse_id(to)?, previous_name };
        operation.apply(&mut self.editor).map(|_| ()).map_err(error)
    }

    #[wasm_bindgen(js_name=deleteRange)]
    pub fn delete_range(&mut self, image: &str, name: &str) -> Result<(), Error> {
        let operation = Operation::DeleteRange { image: Some(parse_id(image)?), name: name.into() };
        operation.apply(&mut self.editor).map(|_| ()).map_err(error)
    }

    /// `start` is the `[x, y]` the stroke begins at.
    pub fn begin(&mut self, image: &str, frame: f64, layer: f64, tool: &str, start: &[f64], color: f64) -> Result<(), Error> {
        let image_index = self.image_index(image)?;
        self.editor.begin(image_index, cel(frame, layer)?, drawing_tool(tool)?, point(start)?, integer(color)?).map_err(error)
    }

    /// As [`WasmEditor::begin`], for a map. The pencil places the tiles in `area` of an image, with their top left on the cell `start`. `area` is
    /// `[x, y, width, height]` in tiles.
    #[wasm_bindgen(js_name=beginOnMap)]
    pub fn begin_on_map(&mut self, map: &str, layer: f64, tool: &str, start: &[f64], image: &str, area: &[f64]) -> Result<(), Error> {
        let (map_index, image_index) = (self.map_index(map)?, self.image_index(image)?);
        let &[x, y, width, height] = area else { return Err(error(EditorError::InvalidDimensions)) };
        let tiles = self.editor.project().tiles_in(image_index, rect(x, y, width, height)?).map_err(error)?;
        self.editor.begin_on_map(map_index, integer(layer)?, drawing_tool(tool)?, point(start)?, tiles).map_err(error)
    }

    pub fn drag(&mut self, dx: f64, dy: f64) -> Result<(), Error> {
        self.editor.drag((integer(dx)?, integer(dy)?)).map_err(error)
    }

    pub fn cancel(&mut self) {
        self.editor.cancel()
    }

    pub fn undo(&mut self) -> Result<Option<usize>, Error> {
        self.step(Direction::Undo)
    }

    pub fn redo(&mut self) -> Result<Option<usize>, Error> {
        self.step(Direction::Redo)
    }

    /// `[x, y, width, height]` around what changed since the last call, in the pixels of an image or the cells of a map, or nothing. A change to another item
    /// is forgotten too.
    #[wasm_bindgen(js_name=takeDirty)]
    pub fn take_dirty(&mut self, item: &str) -> Result<Vec<u32>, Error> {
        let shown = self.target(item)?.id(self.editor.project());
        let dirty = self.editor.take_dirty().filter(|&(changed, _)| changed == shown);
        Ok(dirty.map_or_else(Vec::new, |(_, r)| vec![r.x, r.y, r.width, r.height]))
    }

    #[wasm_bindgen(js_name=canUndo)]
    pub fn can_undo(&self) -> bool {
        self.editor.change_set().can_undo
    }

    #[wasm_bindgen(js_name=canRedo)]
    pub fn can_redo(&self) -> bool {
        self.editor.change_set().can_redo
    }

    pub fn revision(&self) -> u64 {
        self.editor.revision()
    }

    pub fn commit(&mut self) -> Result<(), Error> {
        self.editor.commit().map(|_| ()).map_err(|reason| error(refused_tiles(reason)))
    }

    /// Ends the work on an image or a map: applies what floats, drops an unfinished stroke, then forgets what was copied and every undo and redo. When what
    /// floats cannot be applied it is dropped, the rest is done all the same, and the error tells why.
    pub fn leave(&mut self) -> Result<(), Error> {
        if !self.is_floating() {
            self.cancel();
        }
        let applied = self.commit();
        self.clipboard = None;
        self.editor.clear_history();
        applied
    }

    pub fn rgba(&self, image: &str, frame: f64, x: f64, y: f64, width: f64, height: f64) -> Result<Vec<u8>, Error> {
        self.editor.rgba(self.image_index(image)?, integer(frame)?, rect(x, y, width, height)?).map_err(error)
    }

    #[wasm_bindgen(js_name=frameRgba)]
    pub fn frame_rgba(&self, image: &str, frame: f64) -> Result<Vec<u8>, Error> {
        self.image(image)?.rgba(integer(frame)?).map_err(error)
    }
}

impl WasmEditor {
    fn surface(&self, item: &str, frame: Option<f64>, layer: f64) -> Result<Surface, Error> {
        Ok(match self.target(item)? {
            Target::Image(image_index) => Surface::Cel(image_index, cel(frame.ok_or_else(|| error(EditorError::InvalidReference))?, layer)?),
            Target::Map(map_index) => Surface::MapLayer(map_index, integer(layer)?),
        })
    }

    fn copied(&self, item: &str) -> Result<Option<&Clip>, Error> {
        let id = self.target(item)?.id(self.editor.project());
        Ok(self.clipboard.as_ref().filter(|(source, _)| *source == id).map(|(_, clip)| clip))
    }

    fn edit_shown(&mut self, tool: &str, input: &str, item: Option<&str>) -> Result<EditAnswer, Rejection> {
        let mut arguments = serde_json::from_str(input)?;
        let revision = take_revision(&mut arguments)?;
        let call = EditCall::parse(tool, arguments)?;
        self.editor.expect_revision(&revision)?;
        let project = self.editor.project();
        let shown = item.map(|item| project.target(item)).transpose()?.map(|target| target.id(project));
        let Edited { answer, color_changes } = self.editor.apply_call(call, shown.map_or(EditScope::List, EditScope::Item))?;
        self.follow_colors(shown, color_changes);
        Ok(answer)
    }

    fn step(&mut self, direction: Direction) -> Result<Option<usize>, Error> {
        let (change, target, frame) = self.editor.step(direction).map_err(error)?;
        self.follow_colors(Some(target), change.color_change);
        Ok(frame)
    }

    fn apply(&mut self, image: &str, edit: Edit<'_>) -> Result<(), Error> {
        let image_index = self.image_index(image)?;
        let change = self.editor.apply(image_index, edit).map_err(error)?;
        self.follow_colors(Some(Target::Image(image_index).id(self.editor.project())), change.color_change);
        Ok(())
    }

    fn follow_colors(&mut self, target: Option<TargetId>, changes: impl IntoIterator<Item = ColorChange>) {
        self.color_changes = Vec::from_iter(changes);
        if let Some(first_moved) = self.color_changes.iter().map(|change| change.index()).min() {
            self.clipboard.take_if(
                |(source, clip)| matches!(clip, Clip::Pixels(block) if target == Some(*source) && block.values().iter().any(|&color| color >= first_moved)),
            );
        }
    }

    fn sheet(&self, image: &str, columns: Option<f64>) -> Result<Sheet<'_>, Error> {
        self.image(image)?.sheet(columns.map(|columns| integer(columns).unwrap_or_default())).map_err(error)
    }

    fn map_export(&self, map: &str) -> Result<MapExport<'_>, Error> {
        self.editor.project().map_export(self.map_index(map)?).map_err(error)
    }

    fn image(&self, id: &str) -> Result<&Image, Error> {
        Ok(&self.editor.project().images()[self.image_index(id)?])
    }

    fn merged(&self, saved: &js_sys::Uint8Array, items: Vec<String>) -> Result<Project, Error> {
        let mut project = project(saved)?;
        for item in items {
            project.take_contents(self.editor.project(), self.target(&item)?).map_err(error)?;
        }
        Ok(project)
    }

    fn target(&self, id: &str) -> Result<Target, Error> {
        self.editor.project().target(id).map_err(error)
    }

    fn map_index(&self, id: &str) -> Result<usize, Error> {
        let Target::Map(index) = self.target(id)? else { return Err(error(EditorError::InvalidReference)) };
        Ok(index)
    }

    fn image_index(&self, id: &str) -> Result<usize, Error> {
        self.editor.project().image_position(Some(parse_id(id)?)).map_err(error)
    }
}

impl From<Project> for WasmEditor {
    fn from(project: Project) -> Self {
        let session = (js_sys::Math::random() * 2f64.powi(32)) as u32;
        Self { editor: Editor::with_session(project, session), clipboard: None, color_changes: Vec::new() }
    }
}

#[derive(Clone, Copy)]
enum Surface {
    Cel(usize, CelPosition),
    MapLayer(usize, usize),
}

impl Surface {
    fn copy(self, project: &Project, source: Rect) -> Result<Clip, EditorError> {
        match self {
            Self::Cel(image_index, cel) => project.copy(image_index, cel, source).map(Clip::Pixels),
            Self::MapLayer(map_index, layer) => project.copy_tiles(map_index, layer, source).map(Clip::Tiles),
        }
    }

    fn clear(self, editor: &mut Editor, area: Rect) -> Result<(), EditorError> {
        let cleared = match self {
            Self::Cel(image_index, cel) => editor.apply(image_index, Edit::Region(cel, Region::Fill(area, 0))),
            Self::MapLayer(map_index, layer) => editor.apply_to_map(map_index, MapEdit::Region(layer, Region::Fill(area, 0))),
        };
        cleared.map(|_| ())
    }

    fn float(self, editor: &mut Editor, clip: &Clip, at: (i32, i32), cleared: Option<Rect>) -> Result<(), EditorError> {
        match (self, clip) {
            (Self::Cel(image_index, cel), Clip::Pixels(block)) => editor.preview(image_index, cel, Region::placing(block, at, cleared)),
            (Self::MapLayer(map_index, layer), Clip::Tiles(block)) => editor.preview_on_map(map_index, layer, Region::placing(block, at, cleared)),
            (Self::Cel(..), Clip::Tiles(_)) | (Self::MapLayer(..), Clip::Pixels(_)) => Err(EditorError::InvalidReference),
        }
    }
}

#[derive(Clone)]
enum Clip {
    Pixels(Block),
    Tiles(Block<u32>),
}

fn parse_read(tool: &str, input: &str) -> Result<Read, Rejection> {
    parse_call(tool, serde_json::from_str(input)?)
}

fn read_answer(reading: Result<Reading, Rejection>, revision: Option<String>) -> Result<js_sys::Array, JsError> {
    let answer = answer(&reading, revision)?;
    if let Ok(Reading::Image { png, .. }) = reading {
        answer.push(&js_sys::Uint8Array::from(png.as_slice()));
    }
    Ok(answer)
}

fn answer(result: &Result<impl Serialize, Rejection>, revision: Option<String>) -> Result<js_sys::Array, JsError> {
    let text = match result {
        Ok(answer) => serde_json::to_string(answer),
        Err(reason) => serde_json::to_string(&Refusal { reason, revision }),
    }?;
    Ok(js_sys::Array::of2(&result.is_err().into(), &text.into()))
}

fn drawing_tool(name: &str) -> Result<Tool, Error> {
    Ok(match name {
        "pencil" => Tool::Pencil,
        "eraser" => Tool::Eraser,
        "line" => Tool::Line,
        "rectangle" => Tool::Rectangle,
        "fill" => Tool::Fill,
        _ => return Err(Error::new("unknown tool")),
    })
}

fn point(at: &[f64]) -> Result<(u32, u32), Error> {
    let &[x, y] = at else { return Err(error(EditorError::InvalidInput)) };
    Ok((integer(x)?, integer(y)?))
}

fn cel(frame: f64, layer: f64) -> Result<CelPosition, Error> {
    Ok(CelPosition { frame: integer(frame)?, layer: integer(layer)? })
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Result<Rect, Error> {
    Ok(Rect { x: integer(x)?, y: integer(y)?, width: integer(width)?, height: integer(height)? })
}

fn error(reason: impl Into<Rejection>) -> Error {
    let Rejection { error: kind, message, .. } = reason.into();
    let error = Error::new(&message);
    error.set_name(&format!("{kind:?}"));
    error
}

fn project(json: &js_sys::Uint8Array) -> Result<Project, Error> {
    Project::check_json_size_bytes(json.length() as usize).map_err(error)?;
    Project::from_json(json.to_vec()).map_err(error)
}

fn rgba(r: f64, g: f64, b: f64, a: f64) -> Result<[u8; 4], Error> {
    Ok([integer(r)?, integer(g)?, integer(b)?, integer(a)?])
}

fn colors(palette: &js_sys::Uint8Array) -> Result<Vec<[u8; 4]>, Error> {
    if !palette.is_instance_of::<js_sys::Uint8Array>() {
        return Err(error(EditorError::InvalidPalette));
    }
    let bytes = palette.to_vec();
    let (colors, []) = bytes.as_chunks() else { return Err(error(EditorError::InvalidPalette)) };
    Ok(colors.to_vec())
}

fn parse_id<T: FromStr>(id: &str) -> Result<T, Error> {
    id.parse().map_err(|_| error(EditorError::InvalidReference))
}

fn integer<T: TryFrom<i64>>(value: f64) -> Result<T, Error> {
    let whole = (value.fract() == 0.0).then_some(value as i64);
    whole.and_then(|whole| T::try_from(whole).ok()).ok_or_else(|| {
        let error = Error::new("Expected an integer in range");
        error.set_name("InvalidNumber");
        error
    })
}
