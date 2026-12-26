use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use editor_core::{EditorError, Rejection, Sheet};

use crate::{Completed, Existing, Failure, FileErrorKind, cannot_write, parse_project, read_file};

const PROJECT_EXTENSION: &str = ".chiyogami.json";

struct Output {
    path: PathBuf,
    name: PathBuf,
}

/// Puts the PNG under `path` and its coordinates beside it with `.json` instead of `.png`, and returns the name of those.
/// `name` is another way to write `path`, the one that people know: errors and the returned name use it.
/// Links, projects and anything but regular files are never replaced. Both stay as they were unless the PNG could take its name.
pub fn write_sheet(path: &Path, name: &Path, sheet: &Sheet, existing: Existing) -> Result<PathBuf, Failure> {
    let png = Output { path: path.into(), name: name.into() };
    let (image, json) = png.with_coordinates()?;
    let [is_png_taken, is_json_taken] = [png.is_taken()?, json.is_taken()?];
    if existing == Existing::Refuse && (is_png_taken || is_json_taken) {
        let taken = if is_png_taken { &png } else { &json };
        return Err(cannot_write(taken.name.display(), ErrorKind::AlreadyExists.into()));
    }
    let new_png = png.complete(&sheet.to_png()?, is_png_taken)?;
    let new_json = json.complete(sheet.to_json(image)?.as_bytes(), is_json_taken)?;
    publish((&png, new_png), (&json, new_json))?;
    Ok(json.name)
}

impl Output {
    fn with_coordinates(&self) -> Result<(&str, Self), Failure> {
        let image = self.path.file_name().and_then(|name| name.to_str());
        let (image, stem) = image
            .and_then(|image| Some((image, image.strip_suffix(".png").filter(|stem| !stem.is_empty())?)))
            .ok_or_else(|| self.refused("is no name for a sheet; use a name that ends in .png"))?;
        let json = format!("{stem}.json");
        if json.to_lowercase().ends_with(PROJECT_EXTENSION) {
            return Err(self.refused(&format!("would put the coordinates in {json}, a name for projects; use another name")));
        }
        Ok((image, Self { path: self.path.with_file_name(&json), name: self.name.with_file_name(&json) }))
    }

    fn is_taken(&self) -> Result<bool, Failure> {
        let name = self.name.display();
        match fs::symlink_metadata(&self.path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(cannot_write(name, error)),
            Ok(metadata) if !metadata.is_file() => return Err(self.refused("is not a regular file; use another name")),
            Ok(_) => {}
        }
        match read_file(&self.path, &name).and_then(|contents| parse_project(&contents, &name)) {
            Ok(_) | Err(Failure::Core(Rejection { error: EditorError::UnsupportedFormat, .. })) => Err(self.refused("is a project; use another name")),
            Err(Failure::Core(_)) => Ok(true),
            Err(failure) => Err(failure),
        }
    }

    fn complete(&self, contents: &[u8], is_taken: bool) -> Result<Completed, Failure> {
        let existing = if is_taken { Existing::Replace } else { Existing::Refuse };
        Completed::new(&self.path, contents, existing).map_err(|error| cannot_write(self.name.display(), error))
    }

    fn refused(&self, reason: &str) -> Failure {
        Failure::File { error: FileErrorKind::FileAccess, message: format!("{} {reason}", self.name.display()) }
    }
}

fn publish((png, new_png): (&Output, Completed), (json, new_json): (&Output, Completed)) -> Result<(), Failure> {
    let [png, json] = [png, json].map(|output| output.name.display());
    new_png.take_name().map_err(|error| cannot_write(&png, error))?;
    new_json.take_name().map_err(|error| cannot_write(format!("{png} was written without its coordinates, so the two may not match: {json}"), error))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publish_after(interruption: fn(&Path), before: &[(&str, &str)]) -> (Failure, Vec<(String, String)>, String) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        for (name, contents) in before {
            fs::write(directory.path().join(name), contents).expect("write");
        }
        let outputs = ["walk.png", "walk.json"].map(|name| Output { path: directory.path().join(name), name: name.into() });
        let [png, json] = [0, 1].map(|index| outputs[index].complete(b"new", !before.is_empty()).expect("complete"));
        interruption(directory.path());
        let failure = publish((&outputs[0], png), (&outputs[1], json)).expect_err("an interruption");
        let mut after: Vec<_> = fs::read_dir(directory.path())
            .expect("list")
            .map(|entry| entry.expect("entry"))
            .map(|entry| (entry.file_name().into_string().expect("UTF-8"), fs::read_to_string(entry.path()).unwrap_or_else(|_| "a folder".into())))
            .collect();
        after.sort();
        let message = failure.to_string();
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
