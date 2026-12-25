use editor_core::{Block, Edit, Editor, EditorError, LayerEdit, PngPalette, Project, Rect, Region, Tool, Transform};
use js_sys::Error;
use wasm_bindgen::prelude::*;

/// Turns a cel's palette indices into RGBA bytes. `palette` holds four RGBA bytes per entry.
/// Throws for empty or oversized pixel buffers, invalid palette entries or indices, or a palette outside 1 to 256 colors.
#[wasm_bindgen(js_name = celToRgba)]
pub fn cel_to_rgba(pixels: &[u8], palette: &[u8]) -> Result<Vec<u8>, JsError> {
    editor_core::cel_to_rgba(pixels, palette_entries(palette)?).map_err(JsError::from)
}

/// Encodes a cel `width` pixels wide as an RGBA PNG. `palette` holds four RGBA bytes per entry.
/// Throws for zero width, incomplete or empty rows, invalid palette data or indices, or exceeded image limits.
#[wasm_bindgen(js_name = celToPng)]
pub fn cel_to_png(width: u32, pixels: &[u8], palette: &[u8]) -> Result<Vec<u8>, JsError> {
    editor_core::cel_to_png(width, pixels, palette_entries(palette)?).map_err(JsError::from)
}

fn palette_entries(palette: &[u8]) -> Result<&[[u8; 4]], JsError> {
    match palette.as_chunks::<4>() {
        (entries, []) => Ok(entries),
        _ => Err(JsError::new("the palette must hold four RGBA bytes per entry")),
    }
}

#[wasm_bindgen]
pub struct PngImport {
    project: Project,
    palette: PngPalette,
}
#[wasm_bindgen]
impl PngImport {
    pub fn colors(&self) -> usize {
        self.project.colors().len()
    }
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
#[wasm_bindgen]
pub struct WasmEditor {
    editor: Editor,
    clipboard: Option<Block>,
    floating: Option<Floating>,
}

#[wasm_bindgen]
impl WasmEditor {
    #[wasm_bindgen(constructor)]
    pub fn new(name: &str, width: f64, height: f64, palette: &js_sys::Uint8Array) -> Result<Self, Error> {
        if !palette.is_instance_of::<js_sys::Uint8Array>() {
            return Err(error(EditorError::InvalidPalette));
        }
        let project = Project::new(name, number(width)?, number(height)?, palette_entries(&palette.to_vec()).map_err(|_| error(EditorError::InvalidPalette))?)
            .map_err(error)?;
        Ok(Self::from(project))
    }

    pub fn name(&self) -> String {
        self.editor.project().name().to_owned()
    }
    pub fn width(&self) -> u32 {
        self.editor.project().width()
    }
    pub fn height(&self) -> u32 {
        self.editor.project().height()
    }
    pub fn png(&self) -> Result<Vec<u8>, Error> {
        self.editor.project().to_png().map_err(error)
    }

    pub fn json(&self) -> Result<Vec<u8>, Error> {
        self.editor.project().to_json().map(String::into_bytes).map_err(error)
    }

    #[wasm_bindgen(js_name=checkPngSize)]
    pub fn check_png_size(bytes: f64) -> Result<(), Error> {
        if bytes > f64::from(u32::MAX) {
            return Err(error(EditorError::PngTooLarge));
        }
        Project::check_png_size_bytes(number(bytes)? as usize).map_err(error)
    }
    #[wasm_bindgen(js_name=importPng)]
    pub fn import_png(name: &str, bytes: &js_sys::Uint8Array) -> Result<PngImport, Error> {
        Project::check_png_size_bytes(bytes.length() as usize).map_err(error)?;
        let (project, palette) = Project::from_png(name, &bytes.to_vec()).map_err(error)?;
        Ok(PngImport { project, palette })
    }
    #[wasm_bindgen(js_name=checkJsonSize)]
    pub fn check_json_size(bytes: f64) -> Result<(), Error> {
        Project::check_json_size_bytes(number(bytes)? as usize).map_err(error)
    }

    #[wasm_bindgen(js_name=openJson)]
    pub fn open_json(bytes: &js_sys::Uint8Array) -> Result<Self, Error> {
        Project::check_json_size_bytes(bytes.length() as usize).map_err(error)?;
        let data = bytes.to_vec();
        let json = str::from_utf8(&data).map_err(|_| error(EditorError::InvalidJson))?;
        Project::from_json(json).map(Self::from).map_err(error)
    }

    pub fn selection(&mut self, index: f64, action: &str, x: f64, y: f64, width: f64, height: f64) -> Result<(), Error> {
        let index = number(index)? as usize;
        let source = rect(x, y, width, height)?;
        match action {
            "float" => {
                let block = self.editor.project().copy(index, source).map_err(error)?;
                self.floating = Some(Floating::start(&mut self.editor, index, Some(source), block, (source.x as i32, source.y as i32))?);
            }
            "cut" => self.clipboard = Some(self.editor.cut(index, source).map_err(error)?),
            "clear" => {
                self.editor.apply(Edit::Region(index, Region::Clear(source))).map_err(error)?;
            }
            "copy" => self.clipboard = Some(self.editor.project().copy(index, source).map_err(error)?),
            _ => return Err(Error::new("unknown selection action")),
        }
        Ok(())
    }

    pub fn paste(&mut self, index: f64, x: f64, y: f64) -> Result<(), Error> {
        let index = number(index)? as usize;
        let block = self.clipboard.clone().ok_or_else(|| error(EditorError::InvalidReference))?;
        self.floating = Some(Floating::start(&mut self.editor, index, None, block, (offset(x)?, offset(y)?))?);
        Ok(())
    }

    #[wasm_bindgen(js_name=moveTo)]
    pub fn move_to(&mut self, x: f64, y: f64) -> Result<(), Error> {
        self.floating.as_mut().ok_or_else(|| error(EditorError::InvalidReference))?.place(&mut self.editor, (offset(x)?, offset(y)?))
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
        self.floating = Some(Floating::start(&mut self.editor, f.index, f.source, block, f.at)?);
        Ok(())
    }

    pub fn pick(&self, x: f64, y: f64) -> Result<u8, Error> {
        self.editor.project().pick((number(x)?, number(y)?)).map_err(error)
    }

    pub fn colors(&self) -> Vec<u8> {
        self.editor.project().colors().as_flattened().to_vec()
    }

    #[wasm_bindgen(js_name=setColor)]
    pub fn set_color(&mut self, index: f64, r: f64, g: f64, b: f64, a: f64) -> Result<(), Error> {
        self.editor.apply(Edit::SetColor(byte(index)?, rgba(r, g, b, a)?)).map(|_| ()).map_err(error)
    }

    #[wasm_bindgen(js_name=appendColor)]
    pub fn append_color(&mut self, r: f64, g: f64, b: f64, a: f64) -> Result<(), Error> {
        self.editor.apply(Edit::AppendColor(rgba(r, g, b, a)?)).map(|_| ()).map_err(error)
    }

    pub fn layers(&self) -> Result<String, JsError> {
        Ok(serde_json::to_string(self.editor.project().layers())?)
    }

    pub fn rename(&mut self, index: f64, name: &str) -> Result<(), Error> {
        self.editor.apply(Edit::Layer(number(index)? as usize, LayerEdit::Rename(name))).map(|_| ()).map_err(error)
    }

    pub fn layer(&mut self, index: f64, action: &str) -> Result<(), Error> {
        let index = number(index)? as usize;
        let layer = self.editor.project().layers().get(index).ok_or_else(|| error(EditorError::InvalidReference))?;
        let edit = match action {
            "up" => LayerEdit::Reorder(index + 1),
            "down" => LayerEdit::Reorder(index.checked_sub(1).ok_or_else(|| error(EditorError::InvalidReference))?),
            "delete" => LayerEdit::Delete,
            "add" => LayerEdit::AddAbove,
            "lock" => LayerEdit::Locked(!layer.locked),
            "visibility" => LayerEdit::Visible(!layer.visible),
            _ => return Err(Error::new("unknown layer action")),
        };
        self.editor.apply(Edit::Layer(index, edit)).map(|_| ()).map_err(error)
    }

    pub fn begin(&mut self, layer: f64, tool: &str, x: f64, y: f64, color: f64) -> Result<(), Error> {
        let tool = match tool {
            "pencil" => Tool::Pencil,
            "eraser" => Tool::Eraser,
            "line" => Tool::Line,
            "rectangle" => Tool::Rectangle,
            "fill" => Tool::Fill,
            _ => return Err(Error::new("unknown tool")),
        };
        self.editor.begin(number(layer)? as usize, tool, (number(x)?, number(y)?), byte(color)?).map_err(error)
    }

    pub fn drag(&mut self, dx: f64, dy: f64) -> Result<(), Error> {
        self.editor.drag((offset(dx)?, offset(dy)?)).map_err(error)
    }

    pub fn cancel(&mut self) {
        self.floating = None;
        self.editor.cancel()
    }

    pub fn undo(&mut self) -> Result<(), Error> {
        self.editor.undo().map(|_| self.floating = None).map_err(error)
    }

    pub fn redo(&mut self) -> Result<(), Error> {
        self.editor.redo().map(|_| ()).map_err(error)
    }

    #[wasm_bindgen(js_name=takeDirty)]
    pub fn take_dirty(&mut self) -> Vec<u32> {
        self.editor.take_dirty().map_or_else(Vec::new, |r| vec![r.x, r.y, r.width, r.height])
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

    pub fn rgba(&self, x: f64, y: f64, width: f64, height: f64) -> Result<Vec<u8>, Error> {
        self.editor.rgba(rect(x, y, width, height)?).map_err(error)
    }
}

impl From<Project> for WasmEditor {
    fn from(project: Project) -> Self {
        Self { editor: Editor::new(project), clipboard: None, floating: None }
    }
}

struct Floating {
    index: usize,
    source: Option<Rect>,
    block: Block,
    at: (i32, i32),
}

impl Floating {
    fn start(editor: &mut Editor, index: usize, source: Option<Rect>, block: Block, at: (i32, i32)) -> Result<Self, Error> {
        let mut next = Self { index, source, block, at };
        next.place(editor, at)?;
        Ok(next)
    }
    fn place(&mut self, editor: &mut Editor, at: (i32, i32)) -> Result<(), Error> {
        let region = match self.source {
            Some(source) => Region::Move(source, at, &self.block),
            None => Region::Paste(at, &self.block),
        };
        editor.preview(self.index, region).map_err(error)?;
        self.at = at;
        Ok(())
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Result<Rect, Error> {
    Ok(Rect { x: number(x)?, y: number(y)?, width: number(width)?, height: number(height)? })
}

fn error(e: EditorError) -> Error {
    let error = Error::new(&e.to_string());
    error.set_name(&format!("{e:?}"));
    error
}

fn number(value: f64) -> Result<u32, Error> {
    if !(0.0..=f64::from(u32::MAX)).contains(&value) || value.fract() != 0.0 {
        return Err(invalid_number());
    }
    Ok(value as u32)
}

fn rgba(r: f64, g: f64, b: f64, a: f64) -> Result<[u8; 4], Error> {
    Ok([byte(r)?, byte(g)?, byte(b)?, byte(a)?])
}

fn byte(value: f64) -> Result<u8, Error> {
    u8::try_from(number(value)?).map_err(|_| invalid_number())
}

fn invalid_number() -> Error {
    let error = Error::new("Expected an integer in range");
    error.set_name("InvalidNumber");
    error
}

fn offset(value: f64) -> Result<i32, Error> {
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&value) || value.fract() != 0.0 {
        return Err(invalid_number());
    }
    Ok(value as i32)
}
