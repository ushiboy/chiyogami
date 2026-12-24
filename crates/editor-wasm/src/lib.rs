use editor_core::{Edit, Editor, EditorError, LayerEdit, Project, Rect, Tool};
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
pub struct WasmEditor {
    editor: Editor,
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
        Ok(Self { editor: Editor::new(project) })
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
        self.editor.cancel()
    }

    pub fn undo(&mut self) -> Result<(), Error> {
        self.editor.undo().map(|_| ()).map_err(error)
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
    }

    pub fn rgba(&self, x: f64, y: f64, width: f64, height: f64) -> Result<Vec<u8>, Error> {
        self.editor.rgba(Rect { x: number(x)?, y: number(y)?, width: number(width)?, height: number(height)? }).map_err(error)
    }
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
