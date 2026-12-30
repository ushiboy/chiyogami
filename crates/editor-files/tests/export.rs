#![cfg(test)]

use std::{fs, path::Path};

use editor_core::{Command, Edit, Editor, FrameEdit, MapEdit, NewFrame, NewImage, NewMap, Project};
use editor_files::{Existing, Failure, Place, write_map, write_sheet};
use tempfile::TempDir;

fn project() -> Project {
    let mut editor = Editor::new(Project::new("Walk").expect("a project"));
    editor.add_image(NewImage { name: "Image 1", width: 2, height: 1, colors: &[[0; 4]], id: None, layer: None, frame: None }).expect("an image");
    editor.apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty })).expect("a second frame");
    editor.project().clone()
}

fn files(entries: &[(&str, &[u8])]) -> TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory");
    for (name, contents) in entries {
        fs::write(directory.path().join(name), contents).expect("write");
    }
    directory
}

fn contents(directory: &TempDir) -> Vec<(String, Vec<u8>)> {
    let mut contents: Vec<_> = fs::read_dir(directory.path())
        .expect("list")
        .map(|entry| entry.expect("entry"))
        .map(|entry| (entry.file_name().into_string().expect("UTF-8"), fs::read(entry.path()).unwrap_or_default()))
        .collect();
    contents.sort();
    contents
}

fn export(directory: &TempDir, name: impl AsRef<Path>, existing: Existing) -> Result<String, (String, String)> {
    let written = write_sheet(&place(directory, &name), &project().images()[0].sheet(None).expect("a sheet"), existing);
    written.map(|json| json.display().to_string()).map_err(|failure| told(directory, &failure))
}

fn place(directory: &TempDir, name: impl AsRef<Path>) -> Place {
    Place { path: directory.path().join(&name), name: name.as_ref().into() }
}

fn told(directory: &TempDir, failure: &Failure) -> (String, String) {
    assert!(!failure.to_string().contains(directory.path().to_str().expect("UTF-8")), "only the given name is told: {failure}");
    let error = serde_json::to_value(failure).expect("JSON")["error"].as_str().expect("a kind").to_owned();
    (error, failure.to_string())
}

fn town_with_tiles_of(images: usize) -> Project {
    let mut editor = Editor::new(Project::new("Town").expect("a project"));
    editor.add_image(NewImage { name: "Image 1", width: 2, height: 1, colors: &[[0; 4]], id: None, layer: None, frame: None }).expect("an image");
    editor.add_image(NewImage { name: "Sea", width: 2, height: 1, colors: &[[0; 4]], id: None, layer: None, frame: None }).expect("an image");
    editor.add_map(NewMap { name: "Village", width: 2, height: 1, tile_size: (1, 1), id: None, layer: None }).expect("a map");
    for image in 0..2 {
        editor.set_tile_size(image, Some((1, 1))).expect("tiles");
    }
    let tiles: Vec<_> = (0..images as u32).map(|image| Command::point((image, 0), 1 + 2 * image)).collect();
    editor.apply_to_map(0, MapEdit::Draw(0, &tiles)).expect("place tiles");
    editor.project().clone()
}

fn export_map(directory: &TempDir, name: &str, images: usize, existing: Existing) -> Result<Vec<String>, (String, String)> {
    let written = write_map(&place(directory, name), &town_with_tiles_of(images).map_export(0).expect("an export"), existing);
    written.map(|pictures| pictures.iter().map(|name| name.display().to_string()).collect()).map_err(|failure| told(directory, &failure))
}

#[track_caller]
fn refused(directory: &TempDir, name: &str, existing: Existing, error: &str, reason: &str) {
    let before = contents(directory);
    let (kind, message) = export(directory, name, existing).expect_err("a refusal");
    assert_eq!(kind, error, "{message}");
    assert!(message.contains(reason), "{message}");
    assert_eq!(contents(directory), before, "no file changes and none is left behind");
}

#[test]
fn req_018_the_png_and_its_coordinates_are_written_side_by_side_under_one_name() {
    let directory = files(&[]);
    assert_eq!(export(&directory, "walk.v2.png", Existing::Refuse), Ok("walk.v2.json".into()), "only the last extension is replaced");
    let project = project();
    let sheet = project.images()[0].sheet(None).expect("a sheet");
    let expected = [("walk.v2.json", sheet.to_json("walk.v2.png").expect("JSON").into_bytes()), ("walk.v2.png", sheet.to_png().expect("PNG"))];
    assert_eq!(contents(&directory), expected.map(|(name, bytes)| (name.to_owned(), bytes)));
}

#[test]
fn req_018_neither_file_is_written_while_either_exists_unless_replacing_is_asked_for() {
    for (taken, reason) in [
        (&["walk.png"][..], "walk.png already exists"),
        (&["walk.json"], "walk.json already exists"),
        (&["walk.png", "walk.json"], "walk.png and walk.json already exist"),
    ] {
        let directory = files(&taken.iter().map(|&name| (name, &b"old"[..])).collect::<Vec<_>>());
        refused(&directory, "walk.png", Existing::Refuse, "FileExists", reason);
        assert_eq!(export(&directory, "walk.png", Existing::Replace), Ok("walk.json".into()));
        assert!(contents(&directory).iter().all(|(_, bytes)| bytes != b"old"), "both are new");
        assert_eq!(export(&directory, "walk.png", Existing::Replace), Ok("walk.json".into()), "a sheet replaces a sheet");
        assert_eq!(contents(&directory).len(), 2, "no temporary file");
    }
}

#[test]
fn req_018_a_png_larger_than_any_project_is_replaced_too() {
    let directory = files(&[("walk.png", &vec![0; 16 * 1024 * 1024 + 1])]);
    assert_eq!(export(&directory, "walk.png", Existing::Replace), Ok("walk.json".into()));
    assert!(fs::read(directory.path().join("walk.png")).expect("read").starts_with(b"\x89PNG"), "the new sheet");
}

#[test]
fn req_018_a_name_that_is_no_png_or_would_become_a_project_is_refused_even_when_replacing() {
    for existing in [Existing::Refuse, Existing::Replace] {
        let directory = files(&[]);
        for name in ["walk", "walk.json", "walk.PNG", ".png", "folder/.png"] {
            refused(&directory, name, existing, "FileAccess", "ends in .png");
        }
        for name in ["hero.chiyogami.png", "Hero.Chiyogami.png", "HERO.CHIYOGAMI.png", ".chiyogami.png"] {
            refused(&directory, name, existing, "FileAccess", "project");
        }
    }
}

#[test]
fn req_018_a_project_under_any_name_is_never_replaced() {
    let current = project().to_json().expect("save");
    let older = br#"{"schema_version":3}"#;
    for name in ["walk.json", "walk.png"] {
        for project in [current.as_bytes(), &older[..]] {
            let directory = files(&[(name, project)]);
            refused(&directory, "walk.png", Existing::Replace, "FileAccess", &format!("{name} is a project"));
        }
    }
}

#[test]
fn req_018_folders_and_missing_parents_are_refused() {
    let directory = files(&[]);
    fs::create_dir(directory.path().join("walk.json")).expect("a folder");
    fs::create_dir(directory.path().join("run.png")).expect("a folder");
    for existing in [Existing::Refuse, Existing::Replace] {
        refused(&directory, "walk.png", existing, "FileAccess", "walk.json");
        refused(&directory, "run.png", existing, "FileAccess", "run.png");
        refused(&directory, "missing/walk.png", existing, "FileAccess", "missing/walk.png");
    }
}

#[cfg(unix)]
#[test]
fn req_018_links_and_pipes_are_refused_wherever_they_lead() {
    use std::{os::unix::fs::symlink, process::Command};

    for taken in ["walk.png", "walk.json"] {
        for leads_to in ["old", "absent", taken] {
            let directory = files(&[("old", b"old")]);
            symlink(leads_to, directory.path().join(taken)).expect("a link");
            for existing in [Existing::Refuse, Existing::Replace] {
                refused(&directory, "walk.png", existing, "FileAccess", &format!("{taken} is not a regular file"));
            }
            assert_eq!(fs::read_link(directory.path().join(taken)).expect("still a link"), Path::new(leads_to));
        }
        let directory = tempfile::tempdir().expect("a temporary directory");
        assert!(Command::new("mkfifo").arg(directory.path().join(taken)).status().expect("mkfifo").success(), "a named pipe");
        let (error, _) = export(&directory, "walk.png", Existing::Replace).expect_err("a pipe");
        assert_eq!((error.as_str(), fs::read_dir(directory.path()).expect("list").count()), ("FileAccess", 1), "{taken}");
    }
}

#[cfg(unix)]
#[test]
fn req_018_a_protected_file_keeps_both_as_they_were() {
    use std::{fs::Permissions, os::unix::fs::PermissionsExt};

    for protected in ["walk.png", "walk.json"] {
        let directory = files(&[("walk.png", b"old"), ("walk.json", b"old")]);
        fs::set_permissions(directory.path().join(protected), Permissions::from_mode(0o444)).expect("protect");
        refused(&directory, "walk.png", Existing::Replace, "FileAccess", protected);
    }
}

const TOWN: [&str; 4] = ["town-tiles-1.png", "town-tiles-2.png", "town.png", "town.tmj"];

#[test]
fn req_021_the_map_and_its_pictures_are_written_side_by_side_under_one_name() {
    let directory = files(&[]);
    let pictures = ["town.v2.png", "town.v2-tiles-1.png", "town.v2-tiles-2.png"];
    assert_eq!(export_map(&directory, "town.v2.tmj", 2, Existing::Refuse), Ok(pictures.map(str::to_owned).to_vec()));
    let town = town_with_tiles_of(2);
    let export = town.map_export(0).expect("an export");
    let mut expected: Vec<_> = export.file_names("town.v2").into_iter().zip(export.contents("town.v2").expect("contents")).collect();
    expected.sort();
    assert_eq!(contents(&directory), expected);
}

#[test]
fn req_021_no_file_is_written_while_any_exists_unless_replacing_is_asked_for() {
    for (taken, reason) in [
        (&["town-tiles-2.png"][..], "town-tiles-2.png already exists"),
        (&["town.tmj", "town.png"], "town.png and town.tmj already exist"),
        (&TOWN, "town.png, town-tiles-1.png, town-tiles-2.png and town.tmj already exist"),
    ] {
        let directory = files(&taken.iter().map(|&name| (name, &b"old"[..])).collect::<Vec<_>>());
        let before = contents(&directory);
        assert_eq!(export_map(&directory, "town.tmj", 2, Existing::Refuse), Err(("FileExists".into(), reason.into())));
        assert_eq!(contents(&directory), before, "no file changes and none is left behind");
        assert_eq!(export_map(&directory, "town.tmj", 2, Existing::Replace).map(|pictures| pictures.len()), Ok(3));
        let after = contents(&directory);
        assert_eq!(after.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), TOWN, "no temporary file");
        assert!(after.iter().all(|(_, bytes)| bytes != b"old"), "all are new");
    }
}

#[test]
fn req_021_a_map_with_fewer_tilesets_leaves_the_picture_it_no_longer_uses() {
    let directory = files(&[]);
    export_map(&directory, "town.tmj", 2, Existing::Refuse).expect("written");
    let before = contents(&directory);
    export_map(&directory, "town.tmj", 1, Existing::Replace).expect("written");
    let after = contents(&directory);
    assert_eq!((after.len(), &after[1]), (4, &before[1]), "town-tiles-2.png stays");
}

#[test]
fn req_021_a_name_that_is_no_map_a_project_or_a_folder_is_refused_even_when_replacing() {
    let project = project().to_json().expect("save");
    for existing in [Existing::Refuse, Existing::Replace] {
        let directory = files(&[("sea-tiles-1.png", project.as_bytes()), ("hill.tmj", project.as_bytes())]);
        fs::create_dir(directory.path().join("lake-tiles-2.png")).expect("a folder");
        let before = contents(&directory);
        for (name, reason) in [
            ("town", "ends in .tmj"),
            ("town.png", "ends in .tmj"),
            ("town.json", "ends in .tmj"),
            (".tmj", "ends in .tmj"),
            ("sea.tmj", "sea-tiles-1.png is a project"),
            ("hill.tmj", "hill.tmj is a project"),
            ("lake.tmj", "lake-tiles-2.png is not a regular file"),
        ] {
            let (error, message) = export_map(&directory, name, 2, existing).expect_err("a refusal");
            assert_eq!(error, "FileAccess", "{message}");
            assert!(message.contains(reason), "{message}");
            assert_eq!(contents(&directory), before, "{name}: nothing changes");
        }
    }
}

#[cfg(unix)]
#[test]
fn req_021_a_protected_file_keeps_all_as_they_were() {
    use std::{fs::Permissions, os::unix::fs::PermissionsExt};

    for protected in TOWN {
        let directory = files(&TOWN.map(|name| (name, &b"old"[..])));
        fs::set_permissions(directory.path().join(protected), Permissions::from_mode(0o444)).expect("protect");
        let before = contents(&directory);
        let (error, message) = export_map(&directory, "town.tmj", 2, Existing::Replace).expect_err("a refusal");
        assert_eq!((error.as_str(), message.starts_with(protected)), ("FileAccess", true), "{message}");
        assert_eq!(contents(&directory), before, "{protected}: nothing changes");
    }
}
