use std::{
    borrow::Cow,
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    path::{Path, PathBuf},
};

use editor_core::{EditAnswer, EditCall, EditScope, Editor, EditorError, Project, Read, Reading, Rejection, SheetLayout};
use editor_files::{Existing, Failure, FileErrorKind, Place, parse_project, read_file, write, write_map, write_sheet};
use serde::Serialize;

use crate::{
    folder::Folder,
    tools::{OpenTool, SaveTool},
};

pub struct Session {
    folder: Option<Folder>,
    opened: Option<Opened>,
    page: Option<PageProject>,
}

impl Session {
    pub const fn new(folder: Option<Folder>) -> Self {
        Self { folder, opened: None, page: None }
    }

    pub fn read(&mut self, read: Read) -> Result<Answer, Reason> {
        match read.without_project() {
            Some(reading) => Ok(Answer::Reading(reading)),
            None => opened(&mut self.opened)?.read(read),
        }
    }

    pub fn edit(&mut self, revision: &str, call: EditCall) -> Result<Answer, Reason> {
        let opened = opened(&mut self.opened)?;
        opened.editor.expect_revision(revision)?;
        if matches!(call, EditCall::Deletion { discard_changes: false, .. }) && opened.has_unsaved_changes() {
            return Err(Reason::unsaved_changes(
                "the project has unsaved changes, and only a saved file brings a deleted image or map back; save them with save_project first, or pass discard_changes: true only if the user agrees to lose what is not saved of it",
            ));
        }
        Ok(Answer::Edited(opened.editor.apply_call(call, EditScope::Project)?.answer))
    }

    pub fn save(&mut self, revision: String, tool: SaveTool) -> Result<Answer, Reason> {
        let Opened { editor, saved } = opened(&mut self.opened)?;
        editor.expect_revision(&revision)?;
        let (answer, file) = write_files(allowed(self.folder.as_ref())?, editor.project(), &revision, saved.file.as_ref(), tool)?;
        if file.is_some() {
            *saved = Saved { revision, file };
        }
        Ok(answer)
    }

    /// Does what [`Session::save`] does with the project that the page gave at `revision` as `json`. The project of the session stays as it is.
    pub fn save_from_page(&mut self, json: &str, revision: String, tool: SaveTool) -> Result<Answer, Reason> {
        let project = parse_project(json.as_bytes(), "the project of the page")?;
        let id = project.id().to_string();
        let own = self.page.as_ref().filter(|page| page.id == id).and_then(|page| page.saved.file.as_ref());
        let (answer, file) = write_files(self.folder()?, &project, &revision, own, tool)?;
        if file.is_some() {
            self.page = Some(PageProject { id, saved: Saved { revision, file } });
        }
        Ok(answer)
    }

    /// `session_number` is a new random number that tells the revisions of the opened project from those of every other one.
    pub fn open(&mut self, tool: OpenTool, discard_changes: bool, session_number: u32) -> Result<Answer, Reason> {
        if !discard_changes && self.opened.as_ref().is_some_and(Opened::has_unsaved_changes) {
            return Err(Reason::REPLACES_UNSAVED_CHANGES);
        }
        let (project, file) = self.load(tool)?;
        let editor = Editor::with_session(project, session_number);
        let saved = Saved { revision: editor.revision_token(), file };
        self.opened.insert(Opened { editor, saved }).read(Read::GetProject {})
    }

    pub fn load(&self, tool: OpenTool) -> Result<(Project, Option<OwnFile>), Reason> {
        match tool {
            OpenTool::CreateProject { name } => Ok((Project::new(&name)?, None)),
            OpenTool::OpenProject { path } => {
                let place = self.folder()?.find_project(Path::new(&path))?;
                if !place.path.exists() {
                    return Err(Failure::refused(path, "does not exist; use the path of an existing file").into());
                }
                let contents = read_file(&place.path, place.name.display())?;
                Ok((parse_project(&contents, place.name.display())?, Some(OwnFile::new(place, &contents))))
            }
        }
    }

    /// Remembers that the page shows `project` at `revision`, as [`Session::load`] gave it with `file`.
    pub fn opened_in_page(&mut self, project: &Project, file: Option<OwnFile>, revision: String) {
        self.page = Some(PageProject { id: project.id().to_string(), saved: Saved { revision, file } });
    }

    /// The revision at which the project of the page was last opened or saved here, or an empty string.
    pub fn saved_page_revision(&self) -> &str {
        self.page.as_ref().map_or("", |page| &page.saved.revision)
    }

    pub fn folder(&self) -> Result<&Folder, Failure> {
        allowed(self.folder.as_ref())
    }

    pub fn revision(&self) -> Option<String> {
        self.opened.as_ref().map(|opened| opened.editor.revision_token())
    }
}

struct Opened {
    editor: Editor,
    saved: Saved,
}

impl Opened {
    fn has_unsaved_changes(&self) -> bool {
        self.editor.revision_token() != self.saved.revision
    }

    fn read(&self, read: Read) -> Result<Answer, Reason> {
        Ok(match self.editor.read(read)? {
            project @ Reading::Project { .. } => {
                Answer::Project { project, path: self.saved.file.as_ref().map(|file| shown(&file.name)), unsaved_changes: self.has_unsaved_changes() }
            }
            reading => Answer::Reading(reading),
        })
    }
}

struct PageProject {
    id: String,
    saved: Saved,
}

struct Saved {
    revision: String,
    file: Option<OwnFile>,
}

pub struct OwnFile {
    name: PathBuf,
    digest: u64,
}

impl OwnFile {
    fn new(place: Place, contents: &[u8]) -> Self {
        Self { name: place.name, digest: digest(contents) }
    }

    fn is_unchanged(&self, place: &Place) -> bool {
        read_file(&place.path, place.name.display()).is_ok_and(|contents| digest(&contents) == self.digest)
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Answer {
    Project {
        #[serde(flatten)]
        project: Reading,
        path: Option<String>,
        unsaved_changes: bool,
    },
    Reading(Reading),
    Edited(EditAnswer),
    Saved {
        revision: String,
        path: String,
    },
    ExportedSheet {
        revision: String,
        path: String,
        json_path: String,
        #[serde(flatten)]
        layout: SheetLayout,
    },
    ExportedMap {
        revision: String,
        path: String,
        image_paths: Vec<String>,
    },
}

impl Answer {
    pub fn png(&self) -> Option<&[u8]> {
        match self {
            Self::Reading(Reading::Image { png, .. }) => Some(png),
            _ => None,
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Reason {
    Shared(Failure),
    Session { error: SessionError, message: Cow<'static, str> },
}

impl Reason {
    pub const REPLACES_UNSAVED_CHANGES: Self = Self::unsaved_changes(
        "the open project has unsaved changes; save them with save_project, or pass discard_changes: true only if the user agrees to lose them",
    );

    pub const fn page_failed(message: String) -> Self {
        Self::Session { error: SessionError::PageFailed, message: Cow::Owned(message) }
    }

    const fn unsaved_changes(message: &'static str) -> Self {
        Self::Session { error: SessionError::UnsavedChanges, message: Cow::Borrowed(message) }
    }
}

impl From<Failure> for Reason {
    fn from(failure: Failure) -> Self {
        Self::Shared(failure)
    }
}

impl From<Rejection> for Reason {
    fn from(rejection: Rejection) -> Self {
        Self::Shared(rejection.into())
    }
}

impl From<EditorError> for Reason {
    fn from(error: EditorError) -> Self {
        Self::Shared(error.into())
    }
}

#[derive(Serialize)]
pub enum SessionError {
    NoProject,
    PageFailed,
    UnsavedChanges,
}

fn opened(opened: &mut Option<Opened>) -> Result<&mut Opened, Reason> {
    opened.as_mut().ok_or(Reason::Session {
        error: SessionError::NoProject,
        message: Cow::Borrowed("no project is open; create one with create_project or open one with open_project"),
    })
}

fn allowed(folder: Option<&Folder>) -> Result<&Folder, Failure> {
    folder.ok_or_else(|| Failure::refused("files", "are not available; ask the user to start chiyogami-mcp with --dir and the directory that may be used"))
}

fn write_files(folder: &Folder, project: &Project, revision: &str, own: Option<&OwnFile>, tool: SaveTool) -> Result<(Answer, Option<OwnFile>), Reason> {
    let revision = revision.to_owned();
    match tool {
        SaveTool::SaveProject { path, overwrite } => {
            let asked = path.map(PathBuf::from).or_else(|| own.map(|file| file.name.clone()));
            let asked =
                asked.ok_or_else(|| Rejection::new(EditorError::InvalidInput, "the project has no file yet; pass path, such as hero.chiyogami.json"))?;
            let place = folder.find_project(&asked)?;
            let existing = match own.filter(|file| place.path.exists() && file.name == place.name) {
                _ if overwrite => Existing::Replace,
                Some(file) if file.is_unchanged(&place) => Existing::Replace,
                Some(_) => {
                    let message = format!("{} was changed outside since it was opened or last saved", shown(&place.name));
                    return Err(suggest_overwrite(Failure::File { error: FileErrorKind::FileChanged, message }).into());
                }
                None => Existing::Refuse,
            };
            let contents = project.to_json()?;
            write(&place.path, place.name.display(), contents.as_bytes(), existing).map_err(suggest_overwrite)?;
            Ok((Answer::Saved { revision, path: shown(&place.name) }, Some(OwnFile::new(place, contents.as_bytes()))))
        }
        SaveTool::ExportSheet { image, path, columns, overwrite } => {
            let place = folder.find(Path::new(&path))?;
            let sheet = project.images()[project.image_position(image)?].sheet(columns)?;
            let json = write_sheet(&place, &sheet, existing(overwrite)).map_err(suggest_overwrite)?;
            Ok((Answer::ExportedSheet { revision, path: shown(&place.name), json_path: shown(&json), layout: sheet.layout() }, None))
        }
        SaveTool::ExportMap { map, path, overwrite } => {
            let place = folder.find(Path::new(&path))?;
            let map = project.map_export(project.map_position(map)?)?;
            let images = write_map(&place, &map, existing(overwrite)).map_err(suggest_overwrite)?;
            let image_paths = images.iter().map(|image| shown(image)).collect();
            Ok((Answer::ExportedMap { revision, path: shown(&place.name), image_paths }, None))
        }
    }
}

const fn existing(overwrite: bool) -> Existing {
    if overwrite { Existing::Replace } else { Existing::Refuse }
}

fn suggest_overwrite(failure: Failure) -> Failure {
    match failure {
        Failure::File { error: error @ (FileErrorKind::FileExists | FileErrorKind::FileChanged), message } => {
            let message = format!("{message}; use another path, or pass overwrite: true only if the user agrees to lose the existing contents");
            Failure::File { error, message }
        }
        other => other,
    }
}

fn shown(name: &Path) -> String {
    name.display().to_string()
}

fn digest(contents: &[u8]) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(contents)
}
