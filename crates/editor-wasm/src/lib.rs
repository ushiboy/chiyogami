use wasm_bindgen::prelude::*;

/// Turns a cel's palette indices into RGBA bytes. `palette` holds four RGBA bytes per entry.
/// Throws when the palette length is not a multiple of four or an index has no entry.
#[wasm_bindgen(js_name = celToRgba)]
pub fn cel_to_rgba(pixels: &[u8], palette: &[u8]) -> Result<Vec<u8>, JsError> {
    editor_core::cel_to_rgba(pixels, palette_entries(palette)?).map_err(JsError::from)
}

/// Encodes a cel `width` pixels wide as an RGBA PNG. `palette` holds four RGBA bytes per entry.
/// Throws when the palette length is not a multiple of four, `pixels` does not fill rows of `width`,
/// or an index has no entry.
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
