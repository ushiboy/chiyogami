use std::str::FromStr;

use editor_core::{
    Block, CelPosition, Direction, Edit, Editor, EditorError, FrameProperty, Image, ImageId, LayerEdit, NewImage, Operation, PngPalette, Project, READ_TOOLS,
    Reading, Rect, Refusal, Region, Rejection, Sheet, SheetLayout, Tool, Transform, parse_call,
};
use js_sys::Error;
use wasm_bindgen::prelude::*;

/// A JSON array of the tools [`WasmEditor::read`] answers, as MCP lists them.
#[wasm_bindgen(js_name = readTools)]
pub fn read_tools() -> String {
    READ_TOOLS.into()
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
/// `image` is one of [`WasmEditor::images`] and says which image to read or edit. A frame ID says it by itself, and what goes on with the stroke or the
/// floating pixels, undoes or redoes stays with the image it began in.
#[wasm_bindgen]
pub struct WasmEditor {
    editor: Editor,
    clipboard: Option<(ImageId, Block)>,
    floating: Option<Floating>,
}

#[wasm_bindgen]
impl WasmEditor {
    #[wasm_bindgen(constructor)]
    pub fn new(name: &str, width: f64, height: f64, palette: &js_sys::Uint8Array) -> Result<Self, Error> {
        Project::new(name, integer(width)?, integer(height)?, &colors(palette)?).map(Self::from).map_err(error)
    }

    /// Answers a call to one of [`read_tools`] from the committed project, without what is being drawn or floats.
    /// `input` is the JSON object of its arguments. `text` is the JSON answer, or the JSON refusal when `isError`.
    #[wasm_bindgen(unchecked_return_type = "[isError: boolean, text: string, png?: Uint8Array]")]
    pub fn read(&self, tool: &str, input: &str) -> Result<js_sys::Array, JsError> {
        let reading = serde_json::from_str(input).map_err(Rejection::from).and_then(|input| self.editor.read(parse_call(tool, input)?));
        let text = match &reading {
            Ok(reading) => serde_json::to_string(reading),
            Err(reason) => serde_json::to_string(&Refusal { reason, revision: Some(self.editor.revision_token()) }),
        }?;
        let answer = js_sys::Array::of2(&reading.is_err().into(), &text.into());
        if let Ok(Reading::Image { png, .. }) = reading {
            answer.push(&js_sys::Uint8Array::from(png.as_slice()));
        }
        Ok(answer)
    }

    pub fn name(&self) -> String {
        self.editor.project().name().to_owned()
    }
    /// Whether both opened the same project, whatever changed in between.
    #[wasm_bindgen(js_name=isSameProject)]
    pub fn is_same_project(&self, other: &Self) -> bool {
        self.editor.project().is_same(other.editor.project())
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
        self.editor.add_drawn_image(other.editor.project().images()[0].clone()).map(|_| ()).map_err(error)
    }
    #[wasm_bindgen(js_name=renameImage)]
    pub fn rename_image(&mut self, image: &str, name: &str) -> Result<(), Error> {
        self.editor.rename_image(self.image_index(image)?, name).map(|_| ()).map_err(error)
    }
    /// Throws the reason [`WasmEditor::delete_image`] would refuse for.
    #[wasm_bindgen(js_name=checkImageDeletion)]
    pub fn check_image_deletion(&self, image: &str) -> Result<(), Error> {
        self.editor.check_image_deletion(self.image_index(image)?).map_err(error)
    }
    #[wasm_bindgen(js_name=deleteImage)]
    pub fn delete_image(&mut self, image: &str) -> Result<(), Error> {
        self.editor.delete_image(self.image_index(image)?).map(|_| ()).map_err(error)
    }
    #[wasm_bindgen(js_name=imageName)]
    pub fn image_name(&self, image: &str) -> Result<String, Error> {
        Ok(self.image(image)?.name().to_owned())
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

    /// Opens another saved state of this project, with the contents of `images` as they are committed here, `added` after the others and everything else as it
    /// was saved. Refuses an image of `images` that is not saved there.
    #[wasm_bindgen(js_name=openWithImages)]
    pub fn open_with_images(&self, saved: &js_sys::Uint8Array, images: Vec<String>, added: Vec<String>) -> Result<Self, Error> {
        let mut opened = project(saved)?;
        for image in images {
            opened.take_contents(self.editor.project(), self.image_index(&image)?).map_err(error)?;
        }
        for image in added {
            opened.take_added(self.editor.project(), self.image_index(&image)?).map_err(error)?;
        }
        Ok(Self::from(opened))
    }

    pub fn selection(&mut self, image: &str, frame: f64, layer: f64, action: &str, bounds: &[f64]) -> Result<(), Error> {
        let image_index = self.image_index(image)?;
        let image = &self.editor.project().images()[image_index];
        let index = cel(frame, layer)?;
        let &[x, y, width, height] = bounds else { return Err(error(EditorError::InvalidDimensions)) };
        let source = rect(x, y, width, height)?;
        match action {
            "float" => {
                let block = image.copy(index, source).map_err(error)?;
                self.floating = Some(Floating::start(&mut self.editor, (image_index, index), Some(source), block, (source.x as i32, source.y as i32))?);
            }
            "cut" => self.clipboard = Some((image.id(), self.editor.cut(image_index, index, source).map_err(error)?)),
            "clear" => {
                self.editor.apply(image_index, Edit::Region(index, Region::Fill(source, 0))).map_err(error)?;
            }
            "copy" => self.clipboard = Some((image.id(), image.copy(index, source).map_err(error)?)),
            _ => return Err(Error::new("unknown selection action")),
        }
        Ok(())
    }

    /// Floats what was last copied or cut, which must have come from the same image.
    pub fn paste(&mut self, image: &str, frame: f64, layer: f64, x: f64, y: f64) -> Result<(), Error> {
        let image_index = self.image_index(image)?;
        let index = cel(frame, layer)?;
        let copied = self.clipboard.as_ref().filter(|(source, _)| *source == self.editor.project().images()[image_index].id());
        let (_, block) = copied.ok_or_else(|| error(EditorError::InvalidReference))?;
        self.floating = Some(Floating::start(&mut self.editor, (image_index, index), None, block.clone(), (integer(x)?, integer(y)?))?);
        Ok(())
    }

    #[wasm_bindgen(js_name=moveTo)]
    pub fn move_to(&mut self, x: f64, y: f64) -> Result<(), Error> {
        self.floating.as_mut().ok_or_else(|| error(EditorError::InvalidReference))?.place(&mut self.editor, (integer(x)?, integer(y)?))
    }

    pub fn bounds(&self) -> Result<Vec<i32>, Error> {
        let f = self.floating.as_ref().ok_or_else(|| error(EditorError::InvalidReference))?;
        Ok(vec![f.at.0, f.at.1, f.block.width() as i32, f.block.height() as i32])
    }

    pub fn transform(&mut self, op: &str) -> Result<(), Error> {
        let f = self.floating.as_ref().ok_or_else(|| error(EditorError::InvalidReference))?;
        let mut block = f.block.clone();
        block.transform(match op {
            "flipX" => Transform::FlipX,
            "flipY" => Transform::FlipY,
            "rotateRight" => Transform::RotateRight,
            _ => return Err(Error::new("unknown transform")),
        });
        self.floating = Some(Floating::start(&mut self.editor, f.cel, f.source, block, f.at)?);
        Ok(())
    }

    pub fn pick(&self, image: &str, frame: f64, x: f64, y: f64) -> Result<u8, Error> {
        self.image(image)?.pick(integer(frame)?, (integer(x)?, integer(y)?)).map_err(error)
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

    pub fn layers(&self, image: &str) -> Result<String, Error> {
        serde_json::to_string(self.image(image)?.layers()).map_err(error)
    }

    pub fn ranges(&self, image: &str) -> Result<String, Error> {
        serde_json::to_string(self.image(image)?.ranges()).map_err(error)
    }

    pub fn rename(&mut self, image: &str, index: f64, name: &str) -> Result<(), Error> {
        self.apply(image, Edit::Layer(integer(index)?, LayerEdit::Rename(name)))
    }

    pub fn layer(&mut self, image: &str, index: f64, action: &str) -> Result<(), Error> {
        let index: usize = integer(index)?;
        let layer = self.image(image)?.layers().get(index).ok_or_else(|| error(EditorError::InvalidReference))?;
        let edit = match action {
            "up" => LayerEdit::Reorder(index + 1),
            "down" => LayerEdit::Reorder(index.checked_sub(1).ok_or_else(|| error(EditorError::InvalidReference))?),
            "delete" => LayerEdit::Delete,
            "add" => LayerEdit::AddAbove(None),
            "lock" => LayerEdit::Locked(!layer.locked),
            "visibility" => LayerEdit::Visible(!layer.visible),
            _ => return Err(Error::new("unknown layer action")),
        };
        self.apply(image, Edit::Layer(index, edit))
    }

    pub fn frame(&mut self, id: &str, action: &str) -> Result<(), Error> {
        let frame = parse_id(id)?;
        let (_, position) = self.editor.project().frame_position(None, Some(frame)).map_err(error)?;
        let reorder = |position| Operation::UpdateFrame { frame, change: FrameProperty::Position(position) };
        let operation = match action {
            "addFrame" => Operation::AddFrame { after: frame, duplicate: false, id: None },
            "duplicateFrame" => Operation::AddFrame { after: frame, duplicate: true, id: None },
            "deleteFrame" => Operation::DeleteFrame { frame },
            "moveFrameLeft" => reorder(position.checked_sub(1).ok_or_else(|| error(EditorError::InvalidReference))?),
            "moveFrameRight" => reorder(position + 1),
            _ => return Err(Error::new("unknown frame action")),
        };
        operation.apply(&mut self.editor).map(|_| ()).map_err(error)
    }

    #[wasm_bindgen(js_name=setDuration)]
    pub fn set_duration(&mut self, id: &str, duration_ms: f64) -> Result<(), Error> {
        let change = FrameProperty::DurationMs(integer(duration_ms).unwrap_or_default());
        Operation::UpdateFrame { frame: parse_id(id)?, change }.apply(&mut self.editor).map(|_| ()).map_err(error)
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
        let &[x, y] = start else { return Err(error(EditorError::InvalidInput)) };
        let tool = match tool {
            "pencil" => Tool::Pencil,
            "eraser" => Tool::Eraser,
            "line" => Tool::Line,
            "rectangle" => Tool::Rectangle,
            "fill" => Tool::Fill,
            _ => return Err(Error::new("unknown tool")),
        };
        self.editor.begin(image_index, cel(frame, layer)?, tool, (integer(x)?, integer(y)?), integer(color)?).map_err(error)
    }

    pub fn drag(&mut self, dx: f64, dy: f64) -> Result<(), Error> {
        self.editor.drag((integer(dx)?, integer(dy)?)).map_err(error)
    }

    pub fn cancel(&mut self) {
        self.floating = None;
        self.editor.cancel()
    }

    pub fn undo(&mut self) -> Result<Option<usize>, Error> {
        let (.., frame) = self.editor.step(Direction::Undo).map_err(error)?;
        self.floating = None;
        Ok(frame)
    }

    pub fn redo(&mut self) -> Result<Option<usize>, Error> {
        self.editor.step(Direction::Redo).map(|(.., frame)| frame).map_err(error)
    }

    /// `[x, y, width, height]` around what changed in the image since the last call, or nothing. A change to another image is forgotten too.
    #[wasm_bindgen(js_name=takeDirty)]
    pub fn take_dirty(&mut self, image: &str) -> Result<Vec<u32>, Error> {
        let shown = self.image(image)?.id();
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

    pub fn commit(&mut self) {
        self.editor.commit();
        self.floating = None;
    }

    /// Ends the work on the image: applies what floats, drops an unfinished stroke, then forgets what was copied and every undo and redo.
    #[wasm_bindgen(js_name=leaveImage)]
    pub fn leave_image(&mut self) {
        if self.floating.is_some() {
            self.commit();
        } else {
            self.cancel();
        }
        self.clipboard = None;
        self.editor.clear_history();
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
    fn apply(&mut self, image: &str, edit: Edit<'_>) -> Result<(), Error> {
        self.editor.apply(self.image_index(image)?, edit).map(|_| ()).map_err(error)
    }

    fn sheet(&self, image: &str, columns: Option<f64>) -> Result<Sheet<'_>, Error> {
        self.image(image)?.sheet(columns.map(|columns| integer(columns).unwrap_or_default())).map_err(error)
    }

    fn image(&self, id: &str) -> Result<&Image, Error> {
        Ok(&self.editor.project().images()[self.image_index(id)?])
    }

    fn image_index(&self, id: &str) -> Result<usize, Error> {
        self.editor.project().image_position(Some(parse_id(id)?)).map_err(error)
    }
}

impl From<Project> for WasmEditor {
    fn from(project: Project) -> Self {
        let session = (js_sys::Math::random() * 2f64.powi(32)) as u32;
        Self { editor: Editor::with_session(project, session), clipboard: None, floating: None }
    }
}

struct Floating {
    cel: (usize, CelPosition),
    source: Option<Rect>,
    block: Block,
    at: (i32, i32),
}

impl Floating {
    fn start(editor: &mut Editor, cel: (usize, CelPosition), source: Option<Rect>, block: Block, at: (i32, i32)) -> Result<Self, Error> {
        let mut next = Self { cel, source, block, at };
        next.place(editor, at)?;
        Ok(next)
    }
    fn place(&mut self, editor: &mut Editor, at: (i32, i32)) -> Result<(), Error> {
        let region = match self.source {
            Some(source) => Region::Move(source, at, &self.block),
            None => Region::Paste(at, &self.block),
        };
        let (image_index, index) = self.cel;
        editor.preview(image_index, index, region).map_err(error)?;
        self.at = at;
        Ok(())
    }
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
