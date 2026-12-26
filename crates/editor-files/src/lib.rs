use std::{
    fmt,
    fs::{self, File, OpenOptions, Permissions},
    io::{self, ErrorKind, Read, Write},
    path::Path,
};

use editor_core::{EditorError, Project, Rejection};
use serde::Serialize;
use tempfile::NamedTempFile;

const CHUNK_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Existing {
    Refuse,
    Replace,
}

/// Serializes to the error JSON shared by every way of using the editor.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Failure {
    Core(Rejection),
    File { error: FileErrorKind, message: String },
}

impl Failure {
    fn in_input(name: impl fmt::Display, error: EditorError) -> Self {
        Self::Core(Rejection::new(error, format!("{name}: {error}")))
    }

    fn access(name: impl fmt::Display, error: io::Error) -> Self {
        Self::File { error: FileErrorKind::FileAccess, message: format!("{name}: {error}") }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        if let Self::Core(Rejection { operation: Some(number), .. }) = self {
            write!(formatter, "operation {number} (counting from 0): ")?;
        }
        let (Self::Core(Rejection { message, .. }) | Self::File { message, .. }) = self;
        formatter.write_str(message)
    }
}

impl From<Rejection> for Failure {
    fn from(rejection: Rejection) -> Self {
        Self::Core(rejection)
    }
}

impl From<EditorError> for Failure {
    fn from(error: EditorError) -> Self {
        Self::Core(error.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum FileErrorKind {
    FileAccess,
    FileExists,
    FileChanged,
}

pub fn read_project(path: &Path) -> Result<Project, Failure> {
    parse_project(&read_file(path, path.display())?, path.display())
}

/// `name` tells people which input failed, here and in the functions below.
pub fn parse_project(contents: &[u8], name: impl fmt::Display) -> Result<Project, Failure> {
    Project::from_json(contents).map_err(|error| Failure::in_input(name, error))
}

pub fn read_file(path: &Path, name: impl fmt::Display) -> Result<Vec<u8>, Failure> {
    read(File::open(path).map_err(|error| Failure::access(&name, error))?, name)
}

/// Stops soon after the byte limit of a project file, so an input without an end is refused too.
pub fn read(mut input: impl Read, name: impl fmt::Display) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    while input.by_ref().take(CHUNK_BYTES).read_to_end(&mut bytes).map_err(|error| Failure::access(&name, error))? > 0 {
        Project::check_json_size_bytes(bytes.len()).map_err(|error| Failure::in_input(&name, error))?;
    }
    Ok(bytes)
}

/// Puts complete contents under `path` or leaves what was there. A replaced file keeps its permissions, and links to it stay links.
pub fn write(path: &Path, name: impl fmt::Display, contents: &[u8], existing: Existing) -> Result<(), Failure> {
    put(path, contents, existing).map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => Failure::File { error: FileErrorKind::FileExists, message: format!("{name} already exists") },
        _ => Failure::access(name, error),
    })
}

fn put(path: &Path, contents: &[u8], existing: Existing) -> io::Result<()> {
    if fs::metadata(path).is_ok_and(|metadata| !metadata.is_file()) {
        return Err(io::Error::other("not a regular file"));
    }
    match existing {
        Existing::Replace if fs::symlink_metadata(path).is_ok() => {
            let target = fs::canonicalize(path)?;
            let permissions = OpenOptions::new().write(true).open(&target)?.metadata()?.permissions();
            complete_beside(&target, contents, Some(permissions))?.persist(&target)
        }
        Existing::Replace => complete_beside(path, contents, None)?.persist(path),
        Existing::Refuse => complete_beside(path, contents, None)?.persist_noclobber(path),
    }?;
    Ok(())
}

fn complete_beside(target: &Path, contents: &[u8], permissions: Option<Permissions>) -> io::Result<NamedTempFile> {
    let directory = target.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let builder = if permissions.is_none() { with_default_permissions() } else { tempfile::Builder::new() };
    let mut file = builder.tempfile_in(directory).map_err(|error| io::Error::from(error.kind()))?;
    file.as_file_mut().write_all(contents)?;
    if let Some(permissions) = permissions {
        file.as_file().set_permissions(permissions)?;
    }
    file.as_file().sync_all()?;
    Ok(file)
}

fn with_default_permissions() -> tempfile::Builder<'static, 'static> {
    #[cfg_attr(not(unix), expect(unused_mut))]
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    builder
}
