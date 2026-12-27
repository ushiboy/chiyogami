use std::sync::Arc;

use editor_core::{EditorError, ImageId, Operation, READ_TOOLS, Read, Rejection, TilemapId, parse_call};
use rmcp::{
    model::{JsonObject, Tool, ToolAnnotations},
    schemars::{self, JsonSchema, generate::SchemaSettings},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

const TAG: &str = "op";
const REVISION: &str = "expected_revision";
const REVISION_NOTE: &str = "The revision in the latest answer. If the project has changed since then, the call is refused, nothing changes and the refusal gives the current revision; look at the project again before you retry";
const UNDO_NOTE: &str = "One call is at most one undo step, and none if nothing changes.";
const DISCARD: &str = "discard_changes";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Edit,
    EditWithoutUndo,
    Deletion,
    History,
    Save,
    Open,
    Page,
}

impl Kind {
    fn of_operation(tool: &str) -> Self {
        match tool {
            "add_image" | "rename_image" | "set_tile_size" | "add_map" | "rename_map" => Self::EditWithoutUndo,
            "delete_image" | "delete_map" => Self::Deletion,
            _ => Self::Edit,
        }
    }

    const fn needs_revision(self) -> bool {
        matches!(self, Self::Edit | Self::EditWithoutUndo | Self::Deletion | Self::History | Self::Save)
    }

    const fn can_lose_work(self) -> bool {
        matches!(self, Self::Deletion | Self::Save | Self::Open)
    }

    const fn discard_note(self) -> Option<&'static str> {
        match self {
            Self::Open => {
                Some("true throws away the unsaved changes of the open project; without it they make the call fail. Only when the user agrees to lose them")
            }
            Self::Deletion => Some(
                "true deletes even though the project has unsaved changes; without it they make the call fail. Only when the user agrees to lose what is not saved of the image or map",
            ),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryTool {
    /// Take back the latest step of the history. That is one edit call with everything it changed, or a run of update_layer calls on visible or locked of one layer. Only the image or map edited last has steps: editing another one, adding, renaming or deleting one, or set_tile_size clears them. The answer gives what changed as image_id or map_id.
    Undo {},
    /// Make the step undone last again. Possible until the next edit.
    Redo {},
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SaveTool {
    /// Save the open project as a file in the directory the server was started with (--dir). Undo still works afterwards, and the revision stays the same.
    SaveProject {
        /// File name or path inside that directory, ending in .chiyogami.json. If omitted, the file the project was opened from or last saved to; required for a project that has none yet
        path: Option<String>,
        /// true replaces another existing file, or one changed outside since it was opened or last saved. Only when the user agrees to lose what is in it
        #[serde(default)]
        overwrite: bool,
    },
    /// Write every frame of one image at its original size, without gaps, as one PNG for a game, and beside it a JSON with the position and duration of each frame and the named ranges, in the form of Aseprite. Both go into the directory the server was started with (--dir). This does not save the project; the project, its history and the revision stay the same.
    ExportSheet {
        image: Option<ImageId>,
        /// File name or path of the PNG inside that directory, ending in .png. The JSON gets the same name ending in .json. Never replaces a project or a link
        path: String,
        /// Number of frames in a row, 1 to the number of frames. If omitted, one row, or as many in a row as fit; a sheet is at most 4096 pixels on each side
        columns: Option<u32>,
        /// true replaces an existing PNG or JSON of that name; without it, neither is written if one of them exists. Only when the user agrees to lose what is in them
        #[serde(default)]
        overwrite: bool,
    },
    /// Write one map, at most 4096 pixels on each side, for a game as the JSON of Tiled (.tmj), and beside it a PNG of its visible layers and one of each image whose tiles are on it. All go into the directory the server was started with (--dir). This does not save the project; the project, its history and the revision stay the same.
    ExportMap {
        /// Map ID from get_project. Required for multiple maps
        map: Option<TilemapId>,
        /// File name or path of the JSON inside that directory, ending in .tmj. town.tmj also makes town.png, town-tiles-1.png and so on. Never replaces a project or a link
        path: String,
        /// true replaces existing files of those names; without it, nothing is written if one of them exists. Only when the user agrees to lose what is in them
        #[serde(default)]
        overwrite: bool,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum OpenTool {
    /// Create a project with one image, which has one empty layer, and open it in place of the open one. Answers like get_project. Only one project is open at a time.
    CreateProject {
        /// Name of the project, up to 300 bytes
        name: String,
        /// Width of the image in pixels, 1 to 1024
        width: u32,
        /// Height of the image in pixels, 1 to 1024
        height: u32,
        /// 1 to 256 colors as #RRGGBBAA. The first is index 0, the transparent one, and must have alpha 00, such as #00000000
        #[serde(deserialize_with = "editor_core::deserialize_colors")]
        #[schemars(with = "Vec<String>")]
        palette: Vec<[u8; 4]>,
    },
    /// Open a project file from the directory the server was started with (--dir), in place of the open project. Answers like get_project. Undo cannot go back to before opening.
    OpenProject {
        /// File name or path inside that directory, ending in .chiyogami.json
        path: String,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PageTool {
    /// Get the connection code for a chiyogami page open in the user's browser. Give it to the user to paste into the page. While it is connected, the reading tools answer from the project in that page, and every other tool is refused until the user presses Disconnect there
    ConnectBrowser {},
}

pub fn definitions() -> serde_json::Result<Vec<(Kind, Tool)>> {
    let reads = serde_json::from_str::<Vec<Tool>>(READ_TOOLS)?;
    let mut tools: Vec<_> = reads.into_iter().map(|tool| (Kind::Read, tool)).collect();
    tools.extend(generated::<Operation>(Kind::of_operation));
    tools.extend(generated::<HistoryTool>(|_| Kind::History));
    tools.extend(generated::<SaveTool>(|_| Kind::Save));
    tools.extend(generated::<OpenTool>(|_| Kind::Open));
    tools.extend(generated::<PageTool>(|_| Kind::Page));
    Ok(tools)
}

pub enum Request {
    Read(Read),
    Change { expected_revision: String, change: Change },
    Open { tool: OpenTool, discard_changes: bool },
    Page(PageTool),
}

pub enum Change {
    Edit(Operation),
    Deletion { operation: Operation, discard_changes: bool },
    History(HistoryTool),
    Save(SaveTool),
}

impl Request {
    pub fn parse(kind: Kind, tool: &str, mut arguments: JsonObject) -> Result<Self, Rejection> {
        Ok(match kind {
            Kind::Read => Self::Read(parse_call(tool, arguments)?),
            Kind::Edit | Kind::EditWithoutUndo => Self::change(tool, arguments, Change::Edit)?,
            Kind::Deletion => {
                let discard_changes = take_discard(&mut arguments)?;
                Self::change(tool, arguments, |operation| Change::Deletion { operation, discard_changes })?
            }
            Kind::History => Self::change(tool, arguments, Change::History)?,
            Kind::Save => Self::change(tool, arguments, Change::Save)?,
            Kind::Open => Self::Open { discard_changes: take_discard(&mut arguments)?, tool: parse_call(tool, arguments)? },
            Kind::Page => Self::Page(parse_call(tool, arguments)?),
        })
    }

    fn change<T: DeserializeOwned>(tool: &str, mut arguments: JsonObject, change: impl FnOnce(T) -> Change) -> Result<Self, Rejection> {
        Ok(Self::Change { expected_revision: take_revision(&mut arguments)?, change: change(parse_call(tool, arguments)?) })
    }
}

fn take_revision(arguments: &mut JsonObject) -> Result<String, Rejection> {
    match arguments.remove(REVISION) {
        Some(Value::String(revision)) => Ok(revision),
        _ => Err(Rejection::new(EditorError::InvalidInput, format!("{REVISION} must be a string, the revision in the latest answer"))),
    }
}

fn take_discard(arguments: &mut JsonObject) -> Result<bool, Rejection> {
    match arguments.remove(DISCARD) {
        None => Ok(false),
        Some(Value::Bool(discard)) => Ok(discard),
        Some(_) => Err(Rejection::new(EditorError::InvalidInput, format!("{DISCARD} must be true or false"))),
    }
}

fn generated<T: JsonSchema>(kind: fn(&str) -> Kind) -> Vec<(Kind, Tool)> {
    let generator = SchemaSettings::default().with(|settings| settings.inline_subschemas = true).into_generator();
    let mut schema = generator.into_root_schema_for::<T>().to_value();
    let Value::Array(variants) = schema["oneOf"].take() else { return Vec::new() };
    variants.into_iter().filter_map(|variant| tool(kind, variant)).collect()
}

fn tool(kind: fn(&str) -> Kind, variant: Value) -> Option<(Kind, Tool)> {
    let Value::Object(mut schema) = variant else { return None };
    let properties = schema.get_mut("properties")?.as_object_mut()?;
    let name = properties.remove(TAG)?["const"].as_str()?.to_owned();
    let kind = kind(&name);
    if kind.needs_revision() {
        properties.insert(REVISION.into(), json!({"type": "string", "description": REVISION_NOTE}));
    }
    if let Some(note) = kind.discard_note() {
        properties.insert(DISCARD.into(), json!({"type": "boolean", "default": false, "description": note}));
    }
    let mut description = schema.remove("description")?.as_str()?.to_owned();
    if kind == Kind::Edit {
        description = format!("{description} {UNDO_NOTE}");
    }
    let required = schema.get_mut("required")?.as_array_mut()?;
    required.retain(|name| name != TAG);
    if kind.needs_revision() {
        required.push(REVISION.into());
    }
    let hints = ToolAnnotations::new().read_only(false).destructive(kind.can_lose_work()).open_world(false);
    Some((kind, Tool::new(name, description, Arc::new(schema)).with_annotations(hints)))
}
