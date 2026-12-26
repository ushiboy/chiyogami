use std::sync::Arc;

use editor_core::{EditorError, Operation, READ_TOOLS, Read, Rejection};
use rmcp::{
    model::{JsonObject, Tool, ToolAnnotations},
    schemars::{self, JsonSchema, generate::SchemaSettings},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

const TAG: &str = "op";
const REVISION: &str = "expected_revision";
const REVISION_NOTE: &str = "The revision in the latest answer. If the project has changed since then, the call is refused, nothing changes and the refusal gives the current revision; look at the project again before you retry";
const UNDO_NOTE: &str = "One call is one undo step, or none if nothing changes.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Edit,
    History,
    Save,
    Open,
    Page,
}

impl Kind {
    const fn needs_revision(self) -> bool {
        matches!(self, Self::Edit | Self::History | Self::Save)
    }

    const fn can_lose_work(self) -> bool {
        matches!(self, Self::Save | Self::Open)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryTool {
    /// Take back the latest edit call that is not undone yet, with everything it changed.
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
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum OpenTool {
    /// Create a project with one empty layer, layer-1, and open it in place of the open one. Answers like get_project. Only one project is open at a time.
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
        /// true throws away the unsaved changes of the open project; without it they make the call fail. Only when the user agrees to lose them
        #[serde(default)]
        discard_changes: bool,
    },
    /// Open a project file from the directory the server was started with (--dir), in place of the open project. Answers like get_project. Undo cannot go back to before opening.
    OpenProject {
        /// File name or path inside that directory, ending in .chiyogami.json
        path: String,
        /// true throws away the unsaved changes of the open project; without it they make the call fail. Only when the user agrees to lose them
        #[serde(default)]
        discard_changes: bool,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PageTool {
    /// Get the connection code for a chiyogami page open in the user's browser. Give it to the user to paste into the page; while it is connected, the other tools run in that page
    ConnectBrowser {},
}

pub fn definitions() -> serde_json::Result<Vec<(Kind, Tool)>> {
    let reads = serde_json::from_str::<Vec<Tool>>(READ_TOOLS)?;
    let mut tools: Vec<_> = reads.into_iter().map(|tool| (Kind::Read, tool)).collect();
    tools.extend(generated::<Operation>(Kind::Edit));
    tools.extend(generated::<HistoryTool>(Kind::History));
    tools.extend(generated::<SaveTool>(Kind::Save));
    tools.extend(generated::<OpenTool>(Kind::Open));
    tools.extend(generated::<PageTool>(Kind::Page));
    Ok(tools)
}

pub enum Request {
    Read(Read),
    Change { expected_revision: String, change: Change },
    Open(OpenTool),
    Page(PageTool),
}

pub enum Change {
    Edit(Operation),
    History(HistoryTool),
    Save(SaveTool),
}

impl Request {
    pub fn parse(kind: Kind, tool: &str, arguments: JsonObject) -> Result<Self, Rejection> {
        Ok(match kind {
            Kind::Read => Self::Read(parse(tool, arguments)?),
            Kind::Edit => Self::change(tool, arguments, Change::Edit)?,
            Kind::History => Self::change(tool, arguments, Change::History)?,
            Kind::Save => Self::change(tool, arguments, Change::Save)?,
            Kind::Open => Self::Open(parse(tool, arguments)?),
            Kind::Page => Self::Page(parse(tool, arguments)?),
        })
    }

    fn change<T: DeserializeOwned>(tool: &str, mut arguments: JsonObject, change: fn(T) -> Change) -> Result<Self, Rejection> {
        Ok(Self::Change { expected_revision: take_revision(&mut arguments)?, change: change(parse(tool, arguments)?) })
    }
}

pub fn invalid_input(message: String) -> Rejection {
    Rejection { message, ..EditorError::InvalidInput.into() }
}

fn parse<T: DeserializeOwned>(tool: &str, mut arguments: JsonObject) -> Result<T, Rejection> {
    if arguments.insert(TAG.into(), tool.into()).is_some() {
        return Err(invalid_input(format!("unknown field `{TAG}`")));
    }
    Ok(serde_json::from_value(arguments.into())?)
}

fn take_revision(arguments: &mut JsonObject) -> Result<String, Rejection> {
    match arguments.remove(REVISION) {
        Some(Value::String(revision)) => Ok(revision),
        _ => Err(invalid_input(format!("{REVISION} must be a string, the revision in the latest answer"))),
    }
}

fn generated<T: JsonSchema>(kind: Kind) -> Vec<(Kind, Tool)> {
    let generator = SchemaSettings::default().with(|settings| settings.inline_subschemas = true).into_generator();
    let mut schema = generator.into_root_schema_for::<T>().to_value();
    let Value::Array(variants) = schema["oneOf"].take() else { return Vec::new() };
    variants.into_iter().filter_map(|variant| Some((kind, tool(kind, variant)?))).collect()
}

fn tool(kind: Kind, variant: Value) -> Option<Tool> {
    let Value::Object(mut schema) = variant else { return None };
    let mut description = schema.remove("description")?.as_str()?.to_owned();
    if kind == Kind::Edit {
        description = format!("{description} {UNDO_NOTE}");
    }
    let required = schema.get_mut("required")?.as_array_mut()?;
    required.retain(|name| name != TAG);
    if kind.needs_revision() {
        required.push(REVISION.into());
    }
    let properties = schema.get_mut("properties")?.as_object_mut()?;
    let name = properties.remove(TAG)?["const"].as_str()?.to_owned();
    if kind.needs_revision() {
        properties.insert(REVISION.into(), json!({"type": "string", "description": REVISION_NOTE}));
    }
    let hints = ToolAnnotations::new().read_only(false).destructive(kind.can_lose_work()).open_world(false);
    Some(Tool::new(name, description, Arc::new(schema)).with_annotations(hints))
}
