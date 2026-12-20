use wasm_bindgen::prelude::*;

/// Turns a cel's palette indices into RGBA bytes. `palette` holds four RGBA bytes per entry.
/// Throws when the palette length is not a multiple of four or an index has no entry.
#[wasm_bindgen(js_name = celToRgba)]
pub fn cel_to_rgba(pixels: &[u8], palette: &[u8]) -> Result<Vec<u8>, JsError> {
    let (entries, []) = palette.as_chunks::<4>() else {
        return Err(JsError::new("the palette must hold four RGBA bytes per entry"));
    };
    editor_core::cel_to_rgba(pixels, entries).ok_or_else(|| JsError::new("a pixel's index is outside the palette"))
}
