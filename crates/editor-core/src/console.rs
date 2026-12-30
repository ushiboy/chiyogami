use std::{collections::HashSet, str::FromStr};

use serde::{Deserialize, Serialize, de::IntoDeserializer};

use crate::{
    EditorError, FrameId, Image, Rect,
    model::{LIMITS, json::colors},
};

const TILE_PX: u32 = 8;
const TRANSPARENT: [u8; 4] = [0; 4];

/// The colors of `2C02G_U_wiki.pal` without repeats, from <https://www.nesdev.org/wiki/PPU_palettes>. The console has no RGB values, so every table differs.
const NES_COLORS: [u32; 54] = [
    0x575757FF, 0x000C8EFF, 0x0800A6FF, 0x340096FF, 0x550061FF, 0x630015FF, 0x5A0000FF, 0x3C0E00FF, 0x112800FF, 0x003B00FF, 0x004200FF, 0x003A05FF, 0x002652FF,
    0x000000FF, 0xA5A5A5FF, 0x0041D9FF, 0x2F1EFFFF, 0x6704F2FF, 0x9400B4FF, 0xAA0057FF, 0xA31800FF, 0x803900FF, 0x4B5B00FF, 0x137600FF, 0x008100FF, 0x007923FF,
    0x006288FF, 0xFFFFFFFF, 0x4A9FFFFF, 0x797EFFFF, 0xAF63FFFF, 0xDD55FFFF, 0xF757C2FF, 0xF76A63FF, 0xDC8810FF, 0xAEA900FF, 0x78C400FF, 0x4AD211FF, 0x2FCF64FF,
    0x2FBDC4FF, 0x414141FF, 0xB9DDFFFF, 0xCAD1FFFF, 0xDEC6FFFF, 0xF0C0FFFF, 0xFCC0EEFF, 0xFDC6CAFF, 0xF5D0AAFF, 0xE4DD95FF, 0xD0E892FF, 0xBDEEA2FF, 0xB2EEC0FF,
    0xB0E8E3FF, 0xB3B3B3FF,
];

#[derive(Clone, Copy, Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Console {
    GameBoy,
    GameBoyColor,
    Nes,
    Snes,
}

/// Without `colors`, every opaque color will do.
#[derive(Debug, Serialize)]
pub struct Profile {
    tile_limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_limit: Option<usize>,
    #[serde(skip_serializing_if = "<[_]>::is_empty", serialize_with = "colors::serialize_packed")]
    colors: &'static [u32],
}

impl Profile {
    fn lacks(&self, color: [u8; 4]) -> bool {
        color[3] < 255 || !self.colors.is_empty() && !self.colors.contains(&u32::from_be_bytes(color))
    }
}

impl Console {
    pub(crate) const fn profile(self) -> Profile {
        match self {
            Self::GameBoy => Profile { tile_limit: 4, image_limit: Some(4), colors: &[] },
            Self::GameBoyColor => Profile { tile_limit: 4, image_limit: None, colors: &[] },
            Self::Nes => Profile { tile_limit: 4, image_limit: None, colors: &NES_COLORS },
            Self::Snes => Profile { tile_limit: 16, image_limit: None, colors: &[] },
        }
    }
}

impl FromStr for Console {
    type Err = serde_json::Error;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::deserialize(name.into_deserializer())
    }
}

#[derive(Serialize)]
pub struct Notices {
    pub(crate) tile_limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) image_colors: Option<ImageColors>,
    pub(crate) wrong_colors: Vec<WrongColor>,
    pub(crate) more_colors: usize,
    pub(crate) crowded_tiles: Vec<CrowdedTile>,
}

#[derive(Debug, Serialize)]
pub struct ImageColors {
    used: usize,
    limit: usize,
}

#[derive(Debug, Serialize)]
pub struct WrongColor {
    #[serde(serialize_with = "colors::serialize_one")]
    color: [u8; 4],
    #[serde(serialize_with = "colors::serialize_one")]
    nearest: [u8; 4],
}

#[derive(Serialize)]
pub(crate) struct CrowdedTile {
    #[serde(skip)]
    pub frame: FrameId,
    #[serde(flatten)]
    pub area: Rect,
    pub colors: usize,
}

impl Image {
    /// Checks the frames at these positions in the order of [`Image::frame_ids`].
    pub fn check_console(&self, console: Console, frames: impl IntoIterator<Item = usize>) -> Result<Notices, EditorError> {
        let profile = console.profile();
        let mut crowded_tiles = Vec::new();
        let mut met = HashSet::new();
        let mut used = Vec::new();
        for index in frames {
            let rgba = self.rgba(index)?;
            let pixels = rgba.as_chunks().0;
            for area in tiles(self.rect()) {
                let mut colors = Vec::new();
                for position in area.positions(self.rect()) {
                    let pixel: [u8; 4] = pixels[position as usize];
                    let color = if pixel[3] == 0 { TRANSPARENT } else { pixel };
                    if !colors.contains(&color) {
                        colors.push(color);
                    }
                }
                if colors.len() > profile.tile_limit {
                    crowded_tiles.push(CrowdedTile { frame: self.frames[index].id, area, colors: colors.len() });
                }
                used.extend(colors.into_iter().filter(|&color| color != TRANSPARENT && met.insert(color)));
            }
        }
        let image_colors = profile.image_limit.filter(|&limit| used.len() > limit).map(|limit| ImageColors { used: used.len(), limit });
        used.retain(|&color| profile.lacks(color));
        let more_colors = cut(&mut used);
        let wrong_colors = used.into_iter().map(|color| WrongColor { color, nearest: nearest(color, profile.colors) }).collect();
        Ok(Notices { tile_limit: profile.tile_limit, image_colors, wrong_colors, more_colors, crowded_tiles })
    }
}

pub(crate) fn cut<T>(notices: &mut Vec<T>) -> usize {
    let more = notices.len().saturating_sub(LIMITS.listed_notices);
    notices.truncate(LIMITS.listed_notices);
    more
}

fn tiles(Rect { width, height, .. }: Rect) -> impl Iterator<Item = Rect> {
    let corners = (0..height).step_by(TILE_PX as usize).flat_map(move |y| (0..width).step_by(TILE_PX as usize).map(move |x| (x, y)));
    corners.map(move |(x, y)| Rect { x, y, width: TILE_PX.min(width - x), height: TILE_PX.min(height - y) })
}

fn nearest([red, green, blue, _]: [u8; 4], colors: &[u32]) -> [u8; 4] {
    let opaque = [red, green, blue, 255];
    let wanted = oklab(opaque);
    let distance = |color: [u8; 4]| oklab(color).iter().zip(wanted).map(|(value, wanted)| (value - wanted).powi(2)).sum::<f64>();
    colors.iter().map(|color| color.to_be_bytes()).min_by(|&one, &other| distance(one).total_cmp(&distance(other))).unwrap_or(opaque)
}

/// <https://bottosson.github.io/posts/oklab/>
fn oklab([red, green, blue, _]: [u8; 4]) -> [f64; 3] {
    const TO_CONES: [[f64; 3]; 3] = [
        [0.412_221_470_8, 0.536_332_536_3, 0.051_445_992_9],
        [0.211_903_498_2, 0.680_699_545_1, 0.107_396_956_6],
        [0.088_302_461_9, 0.281_718_837_6, 0.629_978_700_5],
    ];
    const TO_LAB: [[f64; 3]; 3] = [
        [0.210_454_255_3, 0.793_617_785_0, -0.004_072_046_8],
        [1.977_998_495_1, -2.428_592_205_0, 0.450_593_709_9],
        [0.025_904_037_1, 0.782_771_766_2, -0.808_675_766_0],
    ];
    let linear = [red, green, blue].map(|channel| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    });
    let times = |matrix: [[f64; 3]; 3], vector: [f64; 3]| matrix.map(|row| row.iter().zip(vector).map(|(factor, value)| factor * value).sum::<f64>());
    times(TO_LAB, times(TO_CONES, linear).map(f64::cbrt))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{NES_COLORS, nearest};

    #[test]
    fn req_022_each_of_the_54_nes_colors_is_its_own_nearest_and_that_of_the_colors_beside_it() {
        assert_eq!(NES_COLORS.iter().collect::<HashSet<_>>().len(), 54, "no color twice");
        for color in NES_COLORS.map(u32::to_be_bytes) {
            assert_eq!(nearest(color, &NES_COLORS), color, "itself");
            for channel in 0..3 {
                let mut beside = color;
                beside[channel] = if beside[channel] == 255 { 254 } else { beside[channel] + 1 };
                assert_eq!(nearest(beside, &NES_COLORS), color, "one step in channel {channel}");
            }
        }
    }
}
