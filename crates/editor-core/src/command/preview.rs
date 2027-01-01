use std::{collections::HashMap, sync::Arc};

use super::{Block, ImageCel, MapLayer, Point, Rect, Surface, Target, Tool, bounds, remaining_visits, union};
use crate::{EditorError, Project, history::Change, model::LIMITS};

const FIRST_BLOCK: Point = (0, 0);

#[derive(Clone)]
pub(crate) enum Preview {
    Pixels(Overlay<ImageCel>),
    Cells(Overlay<MapLayer>),
}

impl Preview {
    pub(super) fn target(&self) -> Target {
        match self {
            Self::Pixels(overlay) => overlay.surface.target(),
            Self::Cells(overlay) => overlay.surface.target(),
        }
    }

    pub(super) fn area(&self, project: &Project) -> Option<Rect> {
        match self {
            Self::Pixels(overlay) => overlay.area(project),
            Self::Cells(overlay) => overlay.area(project),
        }
    }

    pub(super) fn floating(&self) -> Option<((i32, i32), (u32, u32))> {
        match self {
            Self::Pixels(overlay) => overlay.floating().map(Floating::place_and_size),
            Self::Cells(overlay) => overlay.floating().map(Floating::place_and_size),
        }
    }

    pub(super) fn drag(&mut self, project: &Project, offset: (i32, i32)) -> Result<Option<Rect>, EditorError> {
        match self {
            Self::Pixels(overlay) => overlay.drag(project, offset),
            Self::Cells(overlay) => overlay.drag(project, offset),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Overlay<S: Surface> {
    pub(crate) surface: S,
    pub(crate) values: HashMap<u32, S::Value>,
    gesture: Gesture<S::Value>,
}

impl<S: Surface> Overlay<S> {
    pub(super) fn staged(surface: S, changes: &[Change<S::Value>], floating: Option<Floating<S::Value>>) -> Self {
        let values = changes.iter().map(|change| (change.position, change.after)).collect();
        Self { surface, values, gesture: floating.map_or(Gesture::Fill, Gesture::Floating) }
    }

    pub(super) fn begin(project: &Project, surface: S, tool: Tool, origin: Point, block: Block<S::Value>) -> Result<(Self, Option<Rect>), EditorError> {
        let stroke = Stroke { tool, origin, last_block: FIRST_BLOCK, block, remaining: LIMITS.batch_pixel_visits };
        let mut overlay = Self { surface, values: HashMap::new(), gesture: Gesture::Stroke(stroke) };
        let dirty = overlay.reach(project, FIRST_BLOCK)?;
        Ok((overlay, dirty))
    }

    pub(super) fn floating(&self) -> Option<&Floating<S::Value>> {
        if let Gesture::Floating(floating) = &self.gesture { Some(floating) } else { None }
    }

    pub(super) fn floated(&self) -> Result<(S, Floating<S::Value>), EditorError> {
        Ok((self.surface, self.floating().ok_or(EditorError::InvalidReference)?.clone()))
    }

    fn area(&self, project: &Project) -> Option<Rect> {
        bounds(self.surface.target().rect(project).width, self.values.keys().copied())
    }

    fn drag(&mut self, project: &Project, (x, y): (i32, i32)) -> Result<Option<Rect>, EditorError> {
        let Gesture::Stroke(Stroke { last_block, block, .. }) = &self.gesture else { return Err(EditorError::InvalidReference) };
        let to = (i64::from(x).div_euclid(block.width().into()), i64::from(y).div_euclid(block.height().into()));
        if *last_block == to { Ok(None) } else { self.reach(project, to) }
    }

    fn reach(&mut self, project: &Project, to: Point) -> Result<Option<Rect>, EditorError> {
        let Gesture::Stroke(stroke) = &mut self.gesture else { return Err(EditorError::InvalidReference) };
        let (_, below) = self.surface.layer(project).ok_or(EditorError::InvalidReference)?;
        let whole = self.surface.target().rect(project);
        let (width, height) = (i64::from(stroke.block.width()), i64::from(stroke.block.height()));
        let mut dirty = None;
        let appends = stroke.tool == Tool::Pencil;
        let from = if appends { stroke.last_block } else { FIRST_BLOCK };
        let blocks = usize::try_from(stroke.tool.visits(from, to)).map_err(|_| EditorError::ResourceLimit)?;
        let visits = blocks.saturating_mul(stroke.block.values().len());
        if appends {
            stroke.remaining = remaining_visits(stroke.remaining, visits)?;
        } else {
            remaining_visits(LIMITS.batch_pixel_visits, visits)?;
            dirty = bounds(whole.width, self.values.keys().copied());
            self.values.clear();
        }
        stroke.tool.visit(from, to, |(x, y)| {
            for ((x, y), value) in stroke.block.placed((stroke.origin.0 + x * width, stroke.origin.1 + y * height), whole) {
                let position = whole.position((x, y));
                if below[position as usize] != value && self.values.insert(position, value).is_none() {
                    let point = Rect { x, y, width: 1, height: 1 };
                    dirty = Some(dirty.map_or(point, |area| union(area, point)));
                }
            }
        });
        stroke.last_block = to;
        Ok(dirty)
    }
}

#[derive(Clone)]
enum Gesture<V> {
    Stroke(Stroke<V>),
    Fill,
    Floating(Floating<V>),
}

#[derive(Clone)]
pub(super) struct Floating<V> {
    pub(super) source: Option<Rect>,
    pub(super) at: (i32, i32),
    pub(super) block: Arc<Block<V>>,
}

impl<V: Copy> Floating<V> {
    fn place_and_size(&self) -> ((i32, i32), (u32, u32)) {
        (self.at, (self.block.width(), self.block.height()))
    }
}

#[derive(Clone)]
struct Stroke<V> {
    tool: Tool,
    origin: Point,
    last_block: Point,
    block: Block<V>,
    remaining: usize,
}
