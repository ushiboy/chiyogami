use crate::{
    Block, EditorError, Project, Rect, Rejection, Tileset,
    grid::{Grid, Size},
    render::Zoom,
};

const PLATE: [u8; 4] = [0, 0, 0, 255];
const DIGIT: [u8; 4] = [255, 255, 255, 255];
const LINE: [u8; 4] = [0x3C, 0x3C, 0x3C, 255];
const DOT_PX: u32 = 2;
const DIGIT_DOTS: Size = Size { w: 3, h: 5 };
const DIGITS: [[u8; DIGIT_DOTS.h as usize]; 10] = [
    [0b010, 0b101, 0b101, 0b101, 0b010],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b110, 0b001, 0b010, 0b100, 0b111],
    [0b110, 0b001, 0b110, 0b001, 0b110],
    [0b001, 0b011, 0b101, 0b111, 0b001],
    [0b111, 0b100, 0b110, 0b001, 0b110],
    [0b100, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b001],
];

pub(crate) struct TileNumbers {
    left_in_area: u32,
    top_in_area: u32,
    tiles: Grid,
    numbers: Block<u32>,
}

impl TileNumbers {
    /// `area` must be inside the image.
    pub(crate) fn of_whole_tiles_in(project: &Project, image_index: usize, area: Rect) -> Result<Self, Rejection> {
        let Some(Tileset { width, height, .. }) = project.images()[image_index].tiles() else {
            return Err(Rejection::new(
                EditorError::InvalidInput,
                "this image has no tiles to number; cut it into tiles with set_tile_size, or omit tile_numbers",
            ));
        };
        let (column, row) = (area.x.div_ceil(width), area.y.div_ceil(height));
        let columns = ((area.x + area.width) / width).saturating_sub(column);
        let rows = ((area.y + area.height) / height).saturating_sub(row);
        if columns * rows == 0 {
            let message = format!("the area holds no whole tile to number; a tile of this image is {width} × {height} pixels, counted from its top left");
            return Err(Rejection::new(EditorError::InvalidInput, message));
        }
        let numbers = project.tiles_in(image_index, Rect { x: column, y: row, width: columns, height: rows })?;
        let tiles = Grid { count: columns * rows, columns, cell: Size { w: width, h: height } };
        Ok(Self { left_in_area: column * width - area.x, top_in_area: row * height - area.y, tiles, numbers })
    }

    pub(crate) const fn tile(&self) -> Size {
        self.tiles.cell
    }

    pub(crate) fn least_scale_that_fits(&self) -> u32 {
        self.numbers.values().iter().max().map_or(1, |&largest| {
            let Size { w, h } = plate(&digits(largest));
            w.div_ceil(self.tile().w).max(h.div_ceil(self.tile().h))
        })
    }

    /// Draws on the picture of the area, which is `width` pixels wide after a zoom of at least `least_scale_that_fits`.
    pub(crate) fn draw(&self, rgba: &mut [u8], width: u32, zoom: Zoom) {
        let pixels = rgba.as_chunks_mut().0;
        let mut fill = |x: u32, y: u32, size: Size, color: [u8; 4]| {
            for row in pixels.chunks_mut(width as usize).skip(y as usize).take(size.h as usize) {
                row[x as usize..][..size.w as usize].fill(color);
            }
        };
        let (left, top) = (zoom.side(self.left_in_area), zoom.side(self.top_in_area));
        let cell = Size { w: zoom.side(self.tile().w), h: zoom.side(self.tile().h) };
        let tiles = Grid { cell, ..self.tiles };
        let whole = tiles.size();
        fill(left + whole.w - 1, top, Size { w: 1, ..whole }, LINE);
        fill(left, top + whole.h - 1, Size { h: 1, ..whole }, LINE);
        for (corner, &number) in tiles.corners().zip(self.numbers.values()) {
            let (left, top, digits) = (left + corner.x, top + corner.y, digits(number));
            fill(left, top, Size { w: 1, ..cell }, LINE);
            fill(left, top, Size { h: 1, ..cell }, LINE);
            fill(left, top, plate(&digits), PLATE);
            for (digit_left, digit) in (1..).step_by(DIGIT_DOTS.w as usize + 1).zip(digits) {
                for (y, row) in (1..).zip(DIGITS[digit]) {
                    for x in (0..DIGIT_DOTS.w).filter(|x| row >> (DIGIT_DOTS.w - 1 - x) & 1 == 1) {
                        fill(left + (digit_left + x) * DOT_PX, top + y * DOT_PX, Size { w: DOT_PX, h: DOT_PX }, DIGIT);
                    }
                }
            }
        }
    }
}

fn digits(number: u32) -> Vec<usize> {
    number.to_string().bytes().map(|digit| usize::from(digit - b'0')).collect()
}

const fn plate(digits: &[usize]) -> Size {
    Size { w: (digits.len() as u32 * (DIGIT_DOTS.w + 1) + 1) * DOT_PX, h: (DIGIT_DOTS.h + 2) * DOT_PX }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn req_016_any_two_digits_differ_in_at_least_three_dots() {
        for (one, rows) in DIGITS.iter().enumerate() {
            for (other, others) in DIGITS.iter().enumerate().skip(one + 1) {
                let differing: u32 = rows.iter().zip(others).map(|(row, other)| (row ^ other).count_ones()).sum();
                assert!(differing >= 3, "{one} and {other} differ in {differing} dots");
            }
        }
    }
}
