use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Added, Addition, ChangeSet, ColorChange, Direction, Editor, EditorError, EditorState, Operation, Patch, Project, Rejection, TargetId, parse_call};

pub const EXPECTED_REVISION: &str = "expected_revision";
pub const DISCARD_CHANGES: &str = "discard_changes";
pub const APPLY_OPERATIONS: &str = "apply_operations";
pub const DELETIONS: [&str; 2] = ["delete_image", "delete_map"];

/// A call of a tool that edits the open project, made by an AI agent rather than on the screen. Whether a deletion needs `discard_changes` is for the caller
/// to decide, since only it knows what is saved.
pub enum EditCall {
    Edit(Operation),
    Deletion { operation: Operation, discard_changes: bool },
    Batch(Patch),
    History(HistoryTool),
}

impl EditCall {
    /// `arguments` are those of the tool without `expected_revision`, which [`take_revision`] takes out.
    pub fn parse(tool: &str, mut arguments: Map<String, Value>) -> Result<Self, Rejection> {
        Ok(match tool {
            APPLY_OPERATIONS => {
                refuse_deletions(&arguments)?;
                Self::Batch(Patch::from_json(serde_json::to_vec(&arguments)?)?)
            }
            "undo" | "redo" => Self::History(parse_call(tool, arguments)?),
            _ if DELETIONS.contains(&tool) => Self::Deletion { discard_changes: take_discard(&mut arguments)?, operation: parse_call(tool, arguments)? },
            _ => Self::Edit(parse_call(tool, arguments)?),
        })
    }
}

/// The documentation of the variants and fields is the description of each tool, as with [`Operation`].
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryTool {
    /// Take back the latest step of the history, or several. A step is one edit call, or one operation of apply_operations, with everything it changed, or a run of update_layer calls on visible or locked of one layer; an edit that changed nothing is none. Only the image or map edited last has steps: editing another one, renaming the project, adding, renaming or deleting an image or map, or set_tile_size clears them. The answer gives what changed as image_id or map_id, and as steps how many were taken back. While a page is connected, the history is shared with the user, so this also takes back what the user made there.
    Undo {
        /// How many steps to take back, 1 to 4294967295; 1 if omitted. If there are fewer, all of them
        steps: Option<NonZeroU32>,
    },
    /// Make the step undone last again, or several. Possible until the next edit. Answers like undo.
    Redo {
        /// How many steps to make again, 1 to 4294967295; 1 if omitted. If there are fewer, all of them
        steps: Option<NonZeroU32>,
    },
}

/// What a call may change. A page allows what its user can edit there: the contents of the one image or map it shows, or only the list of them and the name
/// of the project. An image or a map is deleted only in the whole `Project`, by a caller without a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditScope {
    Project,
    List,
    Item(TargetId),
}

impl EditScope {
    pub(crate) fn check(self, operation: &Operation, project: &Project) -> Result<(), Rejection> {
        if self == Self::Project {
            return Ok(());
        }
        if matches!(operation, Operation::DeleteImage { .. } | Operation::DeleteMap { .. }) {
            let message = "an image or a map cannot be deleted while a page is connected, since that cannot be undone; ask the user to delete it there";
            return Err(Rejection::new(EditorError::NotOpenInPage, message));
        }
        self.check_edited(operation.target(project)?.map(|target| target.id(project)))
    }

    fn check_edited(self, edited: Option<TargetId>) -> Result<(), Rejection> {
        let shown = match self {
            Self::Project => return Ok(()),
            Self::List => None,
            Self::Item(shown) => Some(shown),
        };
        if edited == shown {
            return Ok(());
        }
        let next = match edited {
            Some(TargetId::Image(id)) => format!("open the image {id}"),
            Some(TargetId::Map(id)) => format!("open the map {id}"),
            None => "go back to the list of images and maps".into(),
        };
        let message = format!("only what the connected page shows can be edited; ask the user to {next} there, then call get_project and retry");
        Err(Rejection::new(EditorError::NotOpenInPage, message))
    }
}

/// `color_changes` are in the order they happened. With [`EditScope::Item`] they are all in that image.
pub struct Edited {
    pub answer: EditAnswer,
    pub color_changes: Vec<ColorChange>,
}

/// The JSON answer to an edit.
#[derive(Serialize)]
#[serde(untagged)]
pub enum EditAnswer {
    Changed {
        #[serde(flatten)]
        state: EditorState,
        #[serde(flatten)]
        added: Option<Added>,
    },
    ChangedTogether {
        #[serde(flatten)]
        state: EditorState,
        added: Vec<Addition>,
    },
    Stepped {
        #[serde(flatten)]
        state: EditorState,
        #[serde(flatten)]
        target: TargetId,
        steps: u32,
    },
}

impl Editor {
    /// Applies all of the call or, when it is refused, nothing. Unlike [`Editor::step`], an undo during a preview is refused too.
    pub fn apply_call(&mut self, call: EditCall, scope: EditScope) -> Result<Edited, Rejection> {
        self.require_idle().map_err(|error| {
            Rejection::new(error, "the user is drawing or moving something in the page; wait a little, then call get_project and start again from there")
        })?;
        match call {
            EditCall::Edit(operation) | EditCall::Deletion { operation, .. } => {
                let (ChangeSet { added, color_change, .. }, _) = operation.apply_within(self, scope)?;
                Ok(Edited { answer: EditAnswer::Changed { state: self.state(), added }, color_changes: Vec::from_iter(color_change) })
            }
            EditCall::Batch(patch) => {
                let (edited, added, color_changes) = self.clone().apply_patch(patch, scope)?;
                *self = edited;
                Ok(Edited { answer: EditAnswer::ChangedTogether { state: self.state(), added }, color_changes })
            }
            EditCall::History(tool) => {
                if let Some(edited) = self.history_target() {
                    scope.check_edited(Some(edited))?;
                }
                match tool {
                    HistoryTool::Undo { steps } => self.step_together(Direction::Undo, steps),
                    HistoryTool::Redo { steps } => self.step_together(Direction::Redo, steps),
                }
            }
        }
    }

    fn step_together(&mut self, direction: Direction, asked: Option<NonZeroU32>) -> Result<Edited, Rejection> {
        let (first, target, _) = self.step(direction)?;
        let mut color_changes = Vec::from_iter(first.color_change);
        let mut steps = 1;
        while steps < asked.map_or(1, NonZeroU32::get)
            && let Ok((next, ..)) = self.step(direction)
        {
            color_changes.extend(next.color_change);
            steps += 1;
        }
        Ok(Edited { answer: EditAnswer::Stepped { state: self.state(), target, steps }, color_changes })
    }
}

/// Takes the revision the caller expects, for [`Editor::expect_revision`], out of the arguments of a call.
pub fn take_revision(arguments: &mut Map<String, Value>) -> Result<String, Rejection> {
    match arguments.remove(EXPECTED_REVISION) {
        Some(Value::String(revision)) => Ok(revision),
        _ => Err(Rejection::new(EditorError::InvalidInput, format!("{EXPECTED_REVISION} must be a string, the revision in the latest answer"))),
    }
}

/// Takes out whether the user agreed to lose unsaved changes, which is `false` when it is left out.
pub fn take_discard(arguments: &mut Map<String, Value>) -> Result<bool, Rejection> {
    match arguments.remove(DISCARD_CHANGES) {
        None => Ok(false),
        Some(Value::Bool(discard)) => Ok(discard),
        Some(_) => Err(Rejection::new(EditorError::InvalidInput, format!("{DISCARD_CHANGES} must be true or false"))),
    }
}

fn refuse_deletions(arguments: &Map<String, Value>) -> Result<(), Rejection> {
    let operations = arguments.get("operations").and_then(Value::as_array).into_iter().flatten();
    let mut names = operations.map(|operation| operation["op"].as_str().unwrap_or_default()).enumerate();
    names.find(|(_, name)| DELETIONS.contains(name)).map_or(Ok(()), |(number, name)| {
        let message = format!("{name} cannot be undone and may need the user's consent, so it cannot be one of the operations; call {name} on its own");
        Err(Rejection { operation: Some(number), ..Rejection::new(EditorError::InvalidInput, message) })
    })
}
