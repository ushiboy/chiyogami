use std::marker::PhantomData;

use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::value::RawValue;

use crate::{
    ChangeSet, Command, Edit, Editor, EditorError, LayerEdit, LayerId, Project, Rect, Region, Transform,
    model::{
        LIMITS,
        json::{Entries, Object, colors, pixels::index},
    },
};

/// One edit received as JSON. Applying it makes at most one undo step.
/// A `None` in `rows`, written as `..`, leaves the pixel as it is.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    SetPixels {
        layer: LayerId,
        x: u32,
        y: u32,
        #[serde(deserialize_with = "rows")]
        rows: Vec<Vec<Option<u8>>>,
    },
    DrawLine {
        layer: LayerId,
        from: [u32; 2],
        to: [u32; 2],
        color: u8,
    },
    DrawRectangle {
        layer: LayerId,
        from: [u32; 2],
        to: [u32; 2],
        color: u8,
        #[serde(default)]
        filled: bool,
    },
    FloodFill {
        layer: LayerId,
        at: [u32; 2],
        color: u8,
    },
    CopyRegion {
        layer: LayerId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        to: [i32; 2],
        transform: Option<Transform>,
        #[serde(default)]
        erase_source: bool,
    },
    AddLayer {
        above: LayerId,
    },
    DeleteLayer {
        layer: LayerId,
    },
    UpdateLayer {
        layer: LayerId,
        #[serde(deserialize_with = "one_property")]
        change: LayerProperty,
    },
    SetColor {
        index: u8,
        #[serde(deserialize_with = "colors::deserialize_one")]
        rgba: [u8; 4],
    },
    AddColor {
        #[serde(deserialize_with = "colors::deserialize_one")]
        rgba: [u8; 4],
    },
}

impl Operation {
    pub fn apply(self, editor: &mut Editor) -> Result<ChangeSet, Rejection> {
        let project = editor.project();
        let position = |id: LayerId| project.layer_position(&id);
        let (commands, mut block, property): (Vec<_>, _, _);
        let edit = match self {
            Self::SetPixels { layer, x, y, rows } => {
                let layer = position(layer)?;
                commands = (0..)
                    .zip(rows)
                    .flat_map(|(dy, row)| (0..).zip(row).map(move |(dx, color)| ((x.saturating_add(dx), y.saturating_add(dy)), color)))
                    .take(LIMITS.batch_commands + 1)
                    .map(|(point, color)| Command::point(point, color.or_else(|| project.pixel(layer, point)).unwrap_or(0)))
                    .collect();
                Edit::Draw(layer, &commands)
            }
            Self::DrawLine { layer, from, to, color } => {
                commands = vec![Command::line(from.into(), to.into(), color)];
                Edit::Draw(position(layer)?, &commands)
            }
            Self::DrawRectangle { layer, from, to, color, filled: false } => {
                commands = vec![Command::rectangle(from.into(), to.into(), color)];
                Edit::Draw(position(layer)?, &commands)
            }
            Self::DrawRectangle { layer, from, to, color, filled: true } => Edit::Region(position(layer)?, Region::Fill(spanning(from, to), color)),
            Self::FloodFill { layer, at, color } => {
                commands = vec![Command::fill(at.into(), color)];
                Edit::Draw(position(layer)?, &commands)
            }
            Self::CopyRegion { layer, x, y, width, height, to, transform, erase_source } => {
                let layer = position(layer)?;
                let source = Rect { x, y, width, height };
                block = project.copy(layer, source)?;
                if let Some(transform) = transform {
                    block.transform(transform);
                }
                Edit::Region(layer, if erase_source { Region::Move(source, to.into(), &block) } else { Region::Paste(to.into(), &block) })
            }
            Self::AddLayer { above } => Edit::Layer(position(above)?, LayerEdit::AddAbove),
            Self::DeleteLayer { layer } => Edit::Layer(position(layer)?, LayerEdit::Delete),
            Self::UpdateLayer { layer, change } => {
                property = change;
                Edit::Layer(position(layer)?, property.edit())
            }
            Self::SetColor { index, rgba } => Edit::SetColor(index, rgba),
            Self::AddColor { rgba } => Edit::AppendColor(rgba),
        };
        Ok(editor.apply(edit)?)
    }
}

impl Project {
    /// Applies `{"operations": [...]}` in order, all or nothing.
    pub fn apply_patch(self, json: impl AsRef<[u8]>) -> Result<Self, Rejection> {
        Self::check_json_size_bytes(json.as_ref().len())?;
        let Object(Patch { operations }) = serde_json::from_slice(json.as_ref()).map_err(Rejection::invalid_input)?;
        if operations.len() > LIMITS.batch_commands {
            return Err(EditorError::ResourceLimit.into());
        }
        let mut editor = Editor::new(self);
        for (number, operation) in operations.into_iter().enumerate() {
            apply_json(operation, &mut editor).map_err(|rejection| Rejection { operation: Some(number), ..rejection })?;
        }
        Ok(editor.into_project())
    }

    pub(crate) fn layer_position(&self, id: &LayerId) -> Result<usize, Rejection> {
        self.layers().iter().position(|layer| layer.id == *id).ok_or_else(|| Rejection {
            message: format!("no layer has the ID {:?}; use an ID from the project's layer list", id.0),
            ..EditorError::InvalidReference.into()
        })
    }
}

/// Why an operation or a patch was refused. `operation` counts from zero and is absent when the refusal is not about one operation of a patch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Rejection {
    pub error: EditorError,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<usize>,
}

impl Rejection {
    fn invalid_input(error: serde_json::Error) -> Self {
        Self { message: error.to_string(), ..EditorError::InvalidInput.into() }
    }
}

impl From<EditorError> for Rejection {
    fn from(error: EditorError) -> Self {
        Self { operation: None, error, message: error.to_string() }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch<'a> {
    #[serde(borrow, deserialize_with = "operations")]
    operations: Vec<&'a RawValue>,
}

/// `Position` is the final place counted from zero at the bottom.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerProperty {
    Name(String),
    Visible(bool),
    Locked(bool),
    Position(usize),
}

impl LayerProperty {
    fn edit(&self) -> LayerEdit<'_> {
        match self {
            Self::Name(name) => LayerEdit::Rename(name),
            Self::Visible(visible) => LayerEdit::Visible(*visible),
            Self::Locked(locked) => LayerEdit::Locked(*locked),
            Self::Position(position) => LayerEdit::Reorder(*position),
        }
    }
}

fn apply_json(operation: &RawValue, editor: &mut Editor) -> Result<(), Rejection> {
    let Object(operation) = serde_json::from_str::<Object<Operation>>(operation.get()).map_err(Rejection::invalid_input)?;
    operation.apply(editor)?;
    if editor.pixel_visits > LIMITS.batch_pixel_visits {
        return Err(EditorError::ResourceLimit.into());
    }
    Ok(())
}

fn operations<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<&'de RawValue>, D::Error> {
    deserializer.deserialize_seq(Entries(LIMITS.batch_commands, PhantomData))
}

fn spanning(a: [u32; 2], b: [u32; 2]) -> Rect {
    let side = |axis: usize| a[axis].abs_diff(b[axis]).saturating_add(1);
    Rect { x: a[0].min(b[0]), y: a[1].min(b[1]), width: side(0), height: side(1) }
}

fn rows<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Vec<Option<u8>>>, D::Error> {
    let texts = Vec::<String>::deserialize(deserializer)?;
    if texts.iter().any(|text| text.len() != texts[0].len()) {
        return Err(D::Error::custom("expected rows of the same length"));
    }
    let pixel = |pair: &[u8]| if pair == b".." { Some(None) } else { index(pair).map(Some) };
    texts
        .iter()
        .map(|text| text.as_bytes().chunks(2).map(pixel).collect::<Option<_>>().ok_or_else(|| D::Error::custom("expected two hex digits or .. per pixel")))
        .collect()
}

fn one_property<'de, D: Deserializer<'de>>(deserializer: D) -> Result<LayerProperty, D::Error> {
    LayerProperty::deserialize(deserializer).map_err(|error| D::Error::custom(format!("change takes exactly one property: {error}")))
}
