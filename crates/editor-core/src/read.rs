use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::{
    Console, Editor, EditorError, EditorState, FrameId, ImageId, LayerId, ProjectSummary, Rect, Rejection, TilemapId,
    command::{Surface, Target},
    console::{CrowdedTile, ImageColors, Notices, Profile, WrongColor, cut},
    grid::{Grid, Size},
    model::{LIMITS, json::pixels::hex},
    render::Zoom,
    tile_numbers::TileNumbers,
};

/// A JSON array of tools as MCP lists them. `inputSchema` describes the fields of [`Read`] without `op`, which holds the name of the tool.
pub const READ_TOOLS: &str = include_str!("read_tools.json");

/// One question about the committed project, received as JSON.
/// The range of `PreviewImage` counts pixels of an image or tiles of a map and reaches to the edges if omitted. An omitted `scale` is the largest one allowed, and shrinks an area of a map that does not fit at scale 1.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Read {
    GetProject {},
    GetPixels {
        frame: Option<FrameId>,
        layer: LayerId,
        x: u32,
        y: u32,
        width: NonZeroU32,
        height: NonZeroU32,
    },
    GetTiles {
        layer: LayerId,
        x: u32,
        y: u32,
        width: NonZeroU32,
        height: NonZeroU32,
    },
    PreviewImage {
        image: Option<ImageId>,
        #[cfg_attr(feature = "schemars", schemars(with = "Option<String>"))]
        frame: Option<FrameChoice>,
        map: Option<TilemapId>,
        x: Option<u32>,
        y: Option<u32>,
        width: Option<NonZeroU32>,
        height: Option<NonZeroU32>,
        scale: Option<NonZeroU32>,
        tile_numbers: Option<bool>,
    },
    CheckConsole {
        console: Console,
        image: Option<ImageId>,
        frame: Option<FrameId>,
    },
    GetConsole {
        console: Console,
    },
}

impl Read {
    /// The answer if the question is not about a project, so that it can be given when none is open.
    pub const fn without_project(&self) -> Option<Reading> {
        match self {
            Self::GetConsole { console } => Some(Reading::Profile(console.profile())),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "String")]
pub enum FrameChoice {
    All,
    One(FrameId),
}

impl TryFrom<String> for FrameChoice {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text == "all" {
            return Ok(Self::All);
        }
        text.parse().map(Self::One).map_err(|error| format!("frame must be \"all\" or a frame ID from get_project, a UUID: {error}"))
    }
}

/// Serializes to the JSON answer. The PNG travels beside it and is left out.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Reading {
    Project {
        #[serde(flatten)]
        state: EditorState,
        #[serde(flatten)]
        summary: ProjectSummary,
    },
    Pixels {
        revision: String,
        rows: Vec<String>,
    },
    Tiles {
        revision: String,
        rows: Vec<Vec<u32>>,
    },
    Image {
        #[serde(skip)]
        png: Vec<u8>,
        revision: String,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        scale: Zoom,
        /// Present when every frame was asked for.
        #[serde(skip_serializing_if = "Option::is_none")]
        frames: Option<Vec<ShownFrame>>,
    },
    /// The `more_` numbers count what is left out of the lists.
    Console {
        revision: String,
        tile_limit: usize,
        /// Present when the frames use more colors together than the console has at once.
        #[serde(skip_serializing_if = "Option::is_none")]
        image_colors: Option<ImageColors>,
        wrong_colors: Vec<WrongColor>,
        more_colors: usize,
        crowded_tiles: Vec<CrowdedTiles>,
        more_tiles: usize,
    },
    Profile(Profile),
}

/// Each tile is given by the x and y of its top-left pixel and its number of colors.
#[derive(Debug, Serialize)]
pub struct CrowdedTiles {
    frame: FrameId,
    tiles: Vec<(u32, u32, usize)>,
}

/// `position` counts from 0 in playing order, and `at` is the top-left corner of the frame in the PNG.
#[derive(Debug, Serialize)]
pub struct ShownFrame {
    id: FrameId,
    position: usize,
    at: [u32; 2],
    duration_ms: u32,
}

impl Editor {
    pub fn read(&self, read: Read) -> Result<Reading, Rejection> {
        let project = self.project();
        let revision = self.revision_token();
        match read {
            Read::GetProject {} => Ok(Reading::Project { state: self.state(), summary: self.summary() }),
            Read::GetPixels { frame, layer, x, y, width, height } => {
                let (image_index, cel) = project.cel_position(frame, layer)?;
                let image = &project.images()[image_index];
                let pixels = image.pixels(cel).ok_or(EditorError::InvalidReference)?;
                let rect = Rect { x, y, width: width.get(), height: height.get() };
                project.check_block(Target::Image(image_index), rect)?;
                Ok(Reading::Pixels { revision, rows: rows(pixels, rect, image.width()).map(hex).collect() })
            }
            Read::GetTiles { layer, x, y, width, height } => {
                let surface = project.map_layer(layer)?;
                let (_, tiles) = surface.layer(project).ok_or(EditorError::InvalidReference)?;
                let rect = Rect { x, y, width: width.get(), height: height.get() };
                project.check_block(surface.target(), rect)?;
                Ok(Reading::Tiles { revision, rows: rows(tiles, rect, surface.target().rect(project).width).map(<[u32]>::to_vec).collect() })
            }
            Read::PreviewImage { image, frame, map, x, y, width, height, scale, tile_numbers } => {
                let side = LIMITS.preview_side_px;
                let is_numbered = tile_numbers == Some(true);
                let one = |id| project.frame_position(image, id).map(|(image_index, frame)| (Target::Image(image_index), Some(frame)));
                let (target, one) = match (map, frame) {
                    (Some(_), _) if image.is_some() || frame.is_some() => {
                        return Err(Rejection::new(EditorError::InvalidInput, "pass map, or image and frame, but not both"));
                    }
                    (Some(_), _) if is_numbered => {
                        let message = "tile_numbers is only for an image; read the numbers of the tiles on a map with get_tiles";
                        return Err(Rejection::new(EditorError::InvalidInput, message));
                    }
                    (Some(_), _) => (Target::Map(project.map_position(map)?), None),
                    (None, Some(FrameChoice::All)) => (Target::Image(project.image_position(image)?), None),
                    (None, Some(FrameChoice::One(id))) => one(Some(id))?,
                    (None, None) => one(None)?,
                };
                let whole = target.rect(project);
                let (x, width) = span(x, width, whole.width);
                let (y, height) = span(y, height, whole.height);
                let rect = Rect { x, y, width, height };
                let (count, ways_out) = match (target, one) {
                    (Target::Map(map_index), _) => {
                        let (tile_width, tile_height) = project.maps()[map_index].tile_size();
                        (1, format!("omit scale, or preview a smaller area, at scale 1 at most {} × {} tiles", side / tile_width, side / tile_height))
                    }
                    (Target::Image(_), Some(_)) => (1, "preview a smaller area".into()),
                    (Target::Image(image_index), None) => {
                        (project.images()[image_index].frame_ids().len() as u32, "preview a smaller area, or one frame by its ID".into())
                    }
                };
                rect.area(whole).map_err(|error| match error {
                    EditorError::ResourceLimit => Rejection::new(error, format!("a preview is at most {side} pixels on each side; {ways_out}")),
                    _ => project.misplaced(target, error),
                })?;
                let numbers = match target {
                    Target::Image(image_index) if is_numbered => Some(TileNumbers::of_whole_tiles_in(project, image_index, rect)?),
                    _ => None,
                };
                let shown = match target {
                    Target::Map(map_index) => project.maps()[map_index].area_px(rect),
                    Target::Image(_) => rect,
                };
                let longest = shown.width.max(shown.height);
                let grid = |zoom: Zoom| Grid::widest(count, Size { w: zoom.side(shown.width), h: zoom.side(shown.height) }, side);
                let largest = (1..=side / longest).rev().find(|&scale| grid(Zoom::In(scale)).fits(side));
                let least = numbers.as_ref().map_or(1, TileNumbers::least_scale_that_fits);
                let zoom = match (target, &numbers, scale.map(NonZeroU32::get), largest) {
                    (Target::Map(_), _, None, None) => Ok(Zoom::Out(longest.div_ceil(side))),
                    (_, Some(numbers), _, _) if largest.is_none_or(|largest| largest < least) => {
                        let Size { w, h } = numbers.tile();
                        let (columns, rows) = (side / (w * least), side / (h * least));
                        let room = if columns * rows == 0 {
                            format!(
                                "not even one tile of {w} × {h} pixels; omit tile_numbers, and work a number out from first and columns in get_project: first + row × columns + column, both from 0"
                            )
                        } else if count == 1 {
                            format!("at most {columns} × {rows} tiles; {ways_out}")
                        } else {
                            format!("at most {columns} × {rows} tiles of one frame, and fewer of all {count} frames; {ways_out}")
                        };
                        Err(format!(
                            "the tile numbers of this area fit in their tiles at scale {least} or more, at which a preview, at most {side} pixels on each side, holds {room}"
                        ))
                    }
                    (_, _, _, None) => {
                        let subject = if count == 1 { "this area does".into() } else { format!("{count} frames of this area do") };
                        Err(format!("{subject} not fit in a preview, which is at most {side} pixels on each side; {ways_out}"))
                    }
                    (_, _, Some(scale), _) if scale < least => {
                        Err(format!("the tile numbers of this area do not fit in their tiles at this scale; pass scale {least} or more, or omit it"))
                    }
                    (_, _, Some(scale), Some(largest)) if scale > largest => Err(format!(
                        "a preview is at most {side} pixels on each side, so this area allows a scale up to {largest}; lower the scale or {ways_out}"
                    )),
                    (_, _, scale, Some(largest)) => Ok(Zoom::In(scale.unwrap_or(largest))),
                }
                .map_err(|message| Rejection::new(EditorError::ResourceLimit, message))?;
                let grid = grid(zoom);
                let png = grid.to_png(|index| match target {
                    Target::Map(map_index) => project.zoom_map_over_checkerboard(map_index, rect, zoom),
                    Target::Image(image_index) => {
                        let mut rgba = project.images()[image_index].zoom_over_checkerboard(one.unwrap_or(index), rect, zoom)?;
                        if let Some(numbers) = &numbers {
                            numbers.draw(&mut rgba, grid.cell.w, zoom);
                        }
                        Ok(rgba)
                    }
                })?;
                let frames = match (target, one) {
                    (Target::Image(image_index), None) => {
                        let image = &project.images()[image_index];
                        let frames = image.frame_ids().zip(image.durations_ms()).zip(grid.corners()).enumerate();
                        Some(frames.map(|(position, ((id, duration_ms), corner))| ShownFrame { id, position, at: [corner.x, corner.y], duration_ms }).collect())
                    }
                    _ => None,
                };
                Ok(Reading::Image { png, revision, x, y, width, height, scale: zoom, frames })
            }
            Read::CheckConsole { console, image, frame } => {
                let (image_index, frames) = if frame.is_some() {
                    let (image_index, frame) = project.frame_position(image, frame)?;
                    (image_index, frame..frame + 1)
                } else {
                    let image_index = project.image_position(image)?;
                    (image_index, 0..project.images()[image_index].frame_ids().len())
                };
                let Notices { tile_limit, image_colors, wrong_colors, more_colors, mut crowded_tiles } =
                    project.images()[image_index].check_console(console, frames)?;
                let more_tiles = cut(&mut crowded_tiles);
                let of_frame = |tiles: &[CrowdedTile]| CrowdedTiles {
                    frame: tiles[0].frame,
                    tiles: tiles.iter().map(|&CrowdedTile { area: Rect { x, y, .. }, colors, .. }| (x, y, colors)).collect(),
                };
                let crowded_tiles = crowded_tiles.chunk_by(|one, next| one.frame == next.frame).map(of_frame).collect();
                Ok(Reading::Console { revision, tile_limit, image_colors, wrong_colors, more_colors, crowded_tiles, more_tiles })
            }
            Read::GetConsole { console } => Ok(Reading::Profile(console.profile())),
        }
    }
}

fn rows<V>(values: &[V], rect: Rect, width: u32) -> impl Iterator<Item = &[V]> {
    let columns = rect.x as usize..(rect.x + rect.width) as usize;
    values.chunks(width as usize).skip(rect.y as usize).take(rect.height as usize).map(move |row| &row[columns.clone()])
}

fn span(start: Option<u32>, length: Option<NonZeroU32>, side: u32) -> (u32, u32) {
    let start = start.unwrap_or(0);
    (start, length.map_or(side.saturating_sub(start).max(1), NonZeroU32::get))
}
