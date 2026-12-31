use std::sync::Arc;

use editor_core::{
    APPLY_OPERATIONS, DELETIONS, DISCARD_CHANGES, EXPECTED_REVISION, EditCall, HistoryTool, ImageId, Operation, READ_TOOLS, Read, Rejection, TilemapId,
    parse_call, take_discard, take_revision,
};
use rmcp::{
    model::{JsonObject, Tool, ToolAnnotations},
    schemars::{self, JsonSchema, generate::SchemaSettings},
};
use serde::Deserialize;
use serde_json::{Value, json};

const TAG: &str = "op";
const REVISION_NOTE: &str = "The revision in the latest answer. If the project has changed since then, the call is refused, nothing changes and the refusal gives the current revision; look at the project again before you retry";
const UNDO_NOTE: &str = "One call is at most one undo step, and none if nothing changes.";
const OPERATIONS: &str = "operations";
const BATCH_DESCRIPTION: &str = r#"Make several edits in one call, in order and all or nothing: if one is refused, nothing changes and the refusal gives its number as `operation`, counting from 0. Write each as {"op": "flood_fill", "layer": "...", "at": [0, 0], "color": 1}, with the arguments in the definition of that tool. An operation sees the results of those before it; to use a new image, map, layer or frame in the same call, choose its UUID yourself and pass it as id, layer_id or frame_id. For undo, each operation counts as a call of its own; pass steps to undo to take back several. delete_image and delete_map are refused here; call them on their own. The answer lists as `added` the new IDs and color indices with the number of their operation, as they were when it was applied; a later operation such as delete_color may have moved or removed them."#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Edit,
    EditWithoutUndo,
    Deletion,
    Batch,
    History,
    Save,
    Open,
    Page,
}

impl Kind {
    fn of_operation(tool: &str) -> Self {
        match tool {
            "rename_project" | "add_image" | "rename_image" | "set_tile_size" | "add_map" | "rename_map" => Self::EditWithoutUndo,
            _ if DELETIONS.contains(&tool) => Self::Deletion,
            _ => Self::Edit,
        }
    }

    const fn needs_revision(self) -> bool {
        matches!(self, Self::Edit | Self::EditWithoutUndo | Self::Deletion | Self::Batch | Self::History | Self::Save)
    }

    pub const fn uses_files(self) -> bool {
        matches!(self, Self::Save | Self::Open)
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
    /// Write one map for a game as the JSON of Tiled (.tmj), and beside it a PNG of its visible layers and one of each image whose tiles are on it. All go into the directory the server was started with (--dir). This does not save the project; the project, its history and the revision stay the same.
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
    /// Create an empty project with no images, and open it in place of the open one. Add images with add_image. Answers like get_project. Only one project is open at a time.
    CreateProject {
        /// Name of the project, up to 300 bytes
        name: String,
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
    /// Get the connection code for a chiyogami page open in the user's browser. Give it to the user to paste into the page. While it is connected, the reading and editing tools work on the project in that page, which the user edits too, and the user sees each edit at once. A page that shows an image or a map edits only that one, and the page with the list of them edits the list and the name of the project. An answer of NotOpenInPage says what to ask the user to open. Opening, creating, saving and exporting work too, with the files in the directory of the server (--dir); opening and creating replace the project in the page, and answer UnsavedChanges unless it is as save_project, open_project or create_project left it and the page was not loaded again since. Deleting an image or a map is refused until the user presses Disconnect there
    ConnectBrowser {},
}

pub fn definitions() -> serde_json::Result<Vec<(Kind, Tool)>> {
    let reads = serde_json::from_str::<Vec<Tool>>(READ_TOOLS)?;
    let mut tools: Vec<_> = reads.into_iter().map(|tool| (Kind::Read, tool)).collect();
    let edits = generated::<Operation>(Kind::of_operation);
    let batch = batch(&edits);
    tools.extend(edits);
    tools.extend(batch);
    tools.extend(generated::<HistoryTool>(|_| Kind::History));
    tools.extend(generated::<SaveTool>(|_| Kind::Save));
    tools.extend(generated::<OpenTool>(|_| Kind::Open));
    tools.extend(generated::<PageTool>(|_| Kind::Page));
    Ok(tools)
}

pub enum Request {
    Read(Read),
    Edit { expected_revision: String, call: EditCall },
    Save { expected_revision: String, tool: SaveTool },
    Open { tool: OpenTool, discard_changes: bool },
    Page(PageTool),
}

impl Request {
    pub fn parse(kind: Kind, tool: &str, mut arguments: JsonObject) -> Result<Self, Rejection> {
        Ok(match kind {
            Kind::Read => Self::Read(parse_call(tool, arguments)?),
            Kind::Edit | Kind::EditWithoutUndo | Kind::Deletion | Kind::Batch | Kind::History => {
                Self::Edit { expected_revision: take_revision(&mut arguments)?, call: EditCall::parse(tool, arguments)? }
            }
            Kind::Save => Self::Save { expected_revision: take_revision(&mut arguments)?, tool: parse_call(tool, arguments)? },
            Kind::Open => Self::Open { discard_changes: take_discard(&mut arguments)?, tool: parse_call(tool, arguments)? },
            Kind::Page => Self::Page(parse_call(tool, arguments)?),
        })
    }
}

fn batch(edits: &[(Kind, Tool)]) -> Option<(Kind, Tool)> {
    let names: Vec<_> = edits.iter().filter(|(kind, _)| *kind != Kind::Deletion).map(|(_, tool)| &tool.name).collect();
    let operation = json!({
        "type": "object",
        "properties": {TAG: {"type": "string", "enum": names, "description": "Name of the editing tool"}},
        "required": [TAG],
    });
    let variant = json!({
        "type": "object",
        "description": BATCH_DESCRIPTION,
        "properties": {
            TAG: {"const": APPLY_OPERATIONS},
            OPERATIONS: {
                "type": "array",
                "description": "The edits in order, up to 10000. Each is an object with op and the arguments of the tool of that name, without expected_revision",
                "items": operation,
            },
        },
        "required": [TAG, OPERATIONS],
        "additionalProperties": false,
    });
    tool(|_| Kind::Batch, variant)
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
        properties.insert(EXPECTED_REVISION.into(), json!({"type": "string", "description": REVISION_NOTE}));
    }
    if let Some(note) = kind.discard_note() {
        properties.insert(DISCARD_CHANGES.into(), json!({"type": "boolean", "default": false, "description": note}));
    }
    let mut description = schema.remove("description")?.as_str()?.to_owned();
    if kind == Kind::Edit {
        description = format!("{description} {UNDO_NOTE}");
    }
    let required = schema.get_mut("required")?.as_array_mut()?;
    required.retain(|name| name != TAG);
    if kind.needs_revision() {
        required.push(EXPECTED_REVISION.into());
    }
    let hints = ToolAnnotations::new().read_only(false).destructive(kind.can_lose_work()).open_world(false);
    Some((kind, Tool::new(name, description, Arc::new(schema)).with_annotations(hints)))
}
