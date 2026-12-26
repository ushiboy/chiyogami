use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use editor_core::{EditorError, Rejection, Sheet};

use crate::{Completed, Existing, Failure, FileErrorKind, cannot_write, read_project};

const PROJECT_EXTENSION: &str = ".chiyogami.json";

/// Puts the PNG under `path` and its coordinates beside it with `.json` instead of `.png`, and returns where those are.
/// Links, projects and anything but regular files are never replaced. Both stay as they were unless the PNG could take its name.
pub fn write_sheet(path: &Path, sheet: &Sheet, existing: Existing) -> Result<PathBuf, Failure> {
    let (image, json_path) = names(path)?;
    let [is_png_taken, is_json_taken] = [is_taken(path)?, is_taken(&json_path)?];
    if existing == Existing::Refuse && (is_png_taken || is_json_taken) {
        let taken = if is_png_taken { path } else { &json_path };
        return Err(cannot_write(taken.display(), ErrorKind::AlreadyExists.into()));
    }
    let png = complete(path, &sheet.to_png()?, is_png_taken)?;
    let json = complete(&json_path, sheet.to_json(image)?.as_bytes(), is_json_taken)?;
    publish((path, png), (&json_path, json))?;
    Ok(json_path)
}

fn names(path: &Path) -> Result<(&str, PathBuf), Failure> {
    let refuse = |reason: &str| refused(path, reason);
    let image = path.file_name().and_then(|name| name.to_str());
    let (image, stem) = image
        .and_then(|image| Some((image, image.strip_suffix(".png").filter(|stem| !stem.is_empty())?)))
        .ok_or_else(|| refuse("is no name for a sheet; use a name that ends in .png"))?;
    let json = format!("{stem}.json");
    if json.to_lowercase().ends_with(PROJECT_EXTENSION) {
        return Err(refuse(&format!("would put the coordinates in {json}, a name for projects; use another name")));
    }
    Ok((image, path.with_file_name(json)))
}

fn is_taken(path: &Path) -> Result<bool, Failure> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(cannot_write(path.display(), error)),
        Ok(metadata) if !metadata.is_file() => return Err(refused(path, "is not a regular file; use another name")),
        Ok(_) => {}
    }
    match read_project(path) {
        Ok(_) | Err(Failure::Core(Rejection { error: EditorError::UnsupportedFormat, .. })) => Err(refused(path, "is a project; use another name")),
        Err(Failure::Core(_)) => Ok(true),
        Err(failure) => Err(failure),
    }
}

fn complete(path: &Path, contents: &[u8], is_taken: bool) -> Result<Completed, Failure> {
    let existing = if is_taken { Existing::Replace } else { Existing::Refuse };
    Completed::new(path, contents, existing).map_err(|error| cannot_write(path.display(), error))
}

fn publish((png_path, png): (&Path, Completed), (json_path, json): (&Path, Completed)) -> Result<(), Failure> {
    png.take_name().map_err(|error| cannot_write(png_path.display(), error))?;
    json.take_name().map_err(|error| {
        let [png, json] = [png_path, json_path].map(Path::display);
        cannot_write(format!("{png} was written without its coordinates, so the two may not match: {json}"), error)
    })
}

fn refused(path: &Path, reason: &str) -> Failure {
    Failure::File { error: FileErrorKind::FileAccess, message: format!("{} {reason}", path.display()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publish_after(interruption: fn(&Path), before: &[(&str, &str)]) -> (Failure, Vec<(String, String)>, String) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        for (name, contents) in before {
            fs::write(directory.path().join(name), contents).expect("write");
        }
        let paths = ["walk.png", "walk.json"].map(|name| directory.path().join(name));
        let [png, json] = [0, 1].map(|index| complete(&paths[index], b"new", !before.is_empty()).expect("complete"));
        interruption(directory.path());
        let failure = publish((&paths[0], png), (&paths[1], json)).expect_err("an interruption");
        let mut after: Vec<_> = fs::read_dir(directory.path())
            .expect("list")
            .map(|entry| entry.expect("entry"))
            .map(|entry| (entry.file_name().into_string().expect("UTF-8"), fs::read_to_string(entry.path()).unwrap_or_else(|_| "a folder".into())))
            .collect();
        after.sort();
        let message = failure.to_string().replace(&format!("{}/", directory.path().display()), "");
        (failure, after, message)
    }

    fn entries(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        entries.iter().map(|&(name, contents)| (name.to_owned(), contents.to_owned())).collect()
    }

    #[test]
    fn req_018_when_only_the_coordinates_fail_the_error_says_that_the_png_was_written() {
        let (failure, after, message) = publish_after(|folder| fs::write(folder.join("walk.json"), "other").expect("write"), &[]);
        assert!(matches!(failure, Failure::File { error: FileErrorKind::FileExists, .. }), "a file made meanwhile is kept");
        assert_eq!(after, entries(&[("walk.json", "other"), ("walk.png", "new")]));
        assert_eq!(message, "walk.png was written without its coordinates, so the two may not match: walk.json already exists");

        let replace_by_folder = |folder: &Path| {
            fs::remove_file(folder.join("walk.json")).expect("remove");
            fs::create_dir(folder.join("walk.json")).expect("a folder");
        };
        let (failure, after, message) = publish_after(replace_by_folder, &[("walk.png", "old"), ("walk.json", "old")]);
        assert!(matches!(failure, Failure::File { error: FileErrorKind::FileAccess, .. }), "{message}");
        assert_eq!(after, entries(&[("walk.json", "a folder"), ("walk.png", "new")]));
        assert!(message.starts_with("walk.png was written without its coordinates, so the two may not match: walk.json: "), "{message}");
    }

    #[test]
    fn req_018_when_the_png_cannot_take_its_name_neither_file_changes() {
        let (failure, after, message) = publish_after(|folder| fs::write(folder.join("walk.png"), "other").expect("write"), &[]);
        assert!(matches!(failure, Failure::File { error: FileErrorKind::FileExists, .. }));
        assert_eq!((after, message.as_str()), (entries(&[("walk.png", "other")]), "walk.png already exists"));
    }
}
