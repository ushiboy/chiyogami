#![cfg(test)]

#[path = "common/calls.rs"]
mod calls;
mod common;
#[path = "../../editor-core/tests/common/ids.rs"]
mod ids;

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

use calls::{at_revision, bottom, edit, failure, first_image, new_project, success};
use common::{Client, connect};
use editor_core::Project;
use editor_files::{Existing, Place, read_project, write_sheet};
use ids::known_project;
use serde_json::{Value, json};
use tempfile::TempDir;

const STAR: &str = "star.chiyogami.json";
const WALK: &str = "walk.png";
const LIMIT: usize = 16 * 1024 * 1024;

async fn connect_to(folder: &Path) -> Client {
    connect(&["--dir", folder.to_str().expect("UTF-8")]).await
}

async fn folder_and_client() -> (TempDir, Client) {
    let folder = tempfile::tempdir().expect("a temporary directory");
    let client = connect_to(folder.path()).await;
    (folder, client)
}

async fn project(client: &Client) -> Value {
    success(client, "get_project", &json!({})).await
}

async fn create(client: &Client) {
    let mut arguments = new_project();
    arguments["discard_changes"] = true.into();
    success(client, "create_project", &arguments).await;
}

async fn draw(client: &Client, x: u32) {
    let layer = bottom(&project(client).await).clone();
    edit(client, "flood_fill", json!({"layer": layer, "at": [x, 0], "color": 1})).await;
}

async fn save(client: &Client, arguments: Value) -> Value {
    edit(client, "save_project", arguments).await
}

async fn create_walk(client: &Client) {
    create(client).await;
    draw(client, 0).await;
    let mut last = first_image(&project(client).await)["frames"][0]["id"].clone();
    for duration_ms in [120, 80] {
        last = edit(client, "add_frame", json!({"after": last})).await["frame_id"].clone();
        edit(client, "update_frame", json!({"frame": last, "change": {"duration_ms": duration_ms}})).await;
    }
    edit(client, "set_range", json!({"name": "walk", "from": last, "to": last})).await;
}

async fn export(client: &Client, arguments: Value) -> Value {
    edit(client, "export_sheet", arguments).await
}

async fn refused(client: &Client, tool: &str, mut arguments: Value) -> Value {
    let before = project(client).await;
    if tool != "open_project" {
        arguments = at_revision(arguments, &before["revision"]);
    }
    let error = failure(client, tool, &arguments).await;
    assert_eq!(error["revision"], before["revision"], "{tool} {arguments}: the refusal gives the current revision");
    assert_eq!(project(client).await, before, "{tool} {arguments}: the open project is kept");
    error
}

fn message(error: &Value) -> &str {
    error["message"].as_str().expect("a message")
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder).expect("list").map(|entry| entry.expect("entry").file_name().into_string().expect("UTF-8")).collect();
    names.sort();
    names
}

fn contents(folder: &Path) -> Vec<(String, Vec<u8>)> {
    names(folder).into_iter().map(|name| (name.clone(), fs::read(folder.join(name)).unwrap_or_default())).collect()
}

fn mapped() -> &'static str {
    let block = include_str!("../../../docs/file-format.md").split("```json\n").nth(1).expect("the JSON example");
    block.split_once("\n```").expect("the end of the example").0
}

fn stored(name: &str) -> String {
    known_project(&Project::new(name, 3, 2, &[[0; 4], [9, 9, 9, 255]]).expect("a project")).to_json().expect("JSON")
}

#[tokio::test]
async fn req_028_saving_over_a_file_changed_outside_is_refused_and_keeps_it() {
    let (folder, client) = folder_and_client().await;
    let file = folder.path().join(STAR);
    fs::write(&file, stored("Star")).expect("write");
    success(&client, "open_project", &json!({"path": STAR})).await;
    draw(&client, 0).await;
    fs::write(&file, stored("Moon")).expect("write");
    for arguments in [json!({}), json!({"path": STAR}), json!({"overwrite": false})] {
        let error = refused(&client, "save_project", arguments).await;
        assert_eq!(error["error"], "FileChanged", "{error}");
        assert!(["another path", "overwrite: true", "user"].iter().all(|way| message(&error).contains(way)), "what to do next: {error}");
        assert_eq!(fs::read_to_string(&file).expect("read"), stored("Moon"), "the outside change of the same length is kept");
    }
    save(&client, json!({"overwrite": true})).await;
    assert_eq!(read_project(&file).expect("a project").name(), "Star", "replaced on request");
    draw(&client, 0).await;
    save(&client, json!({})).await;
}

#[tokio::test]
async fn req_012_a_saved_project_can_be_checked_by_the_command_line_and_opened_again() {
    let (folder, client) = folder_and_client().await;
    create(&client).await;
    draw(&client, 0).await;
    let edited = project(&client).await;
    assert_eq!((&edited["path"], &edited["unsaved_changes"]), (&Value::Null, &json!(true)), "not saved anywhere");
    assert_eq!(save(&client, json!({"path": STAR})).await, json!({"revision": edited["revision"], "path": STAR}), "saving keeps the revision");
    let saved = project(&client).await;
    assert_eq!(json!([saved["path"], saved["unsaved_changes"], saved["can_undo"]]), json!([STAR, false, true]), "the history stays");
    let file = read_project(&folder.path().join(STAR)).expect("what chiyogami validate reads");
    assert_eq!((file.name(), file.images()[0].pixels(editor_core::CelPosition::FIRST).expect("a layer")), ("Star", &[1; 6][..]), "the drawing");

    edit(&client, "undo", json!({})).await;
    assert_eq!(project(&client).await["unsaved_changes"], true, "undone after saving");
    let opened = success(&client, "open_project", &json!({"path": STAR, "discard_changes": true})).await;
    assert_eq!(json!([opened["name"], opened["path"], opened["unsaved_changes"], opened["can_undo"]]), json!(["Star", STAR, false, false]), "a fresh start");
    assert_ne!(opened["revision"], saved["revision"], "revisions of the time before do not fit");
    let rows = success(&client, "get_pixels", &json!({"layer": bottom(&opened), "x": 0, "y": 0, "width": 3, "height": 2})).await["rows"].clone();
    assert_eq!(rows, json!(["010101", "010101"]), "the saved drawing");
}

#[tokio::test]
async fn req_012_a_project_written_by_other_tools_opens() {
    let (folder, client) = folder_and_client().await;
    let compact = stored("Browser");
    let spaced = serde_json::to_string_pretty(&serde_json::from_str::<Value>(&compact).expect("JSON")).expect("JSON");
    let mut other = json!("00000000-0");
    for (name, contents) in [("compact.chiyogami.json", compact), ("spaced.chiyogami.json", spaced)] {
        fs::write(folder.path().join(name), contents).expect("write");
        let opened = success(&client, "open_project", &json!({"path": name})).await;
        assert_eq!(opened["name"], "Browser", "opened");
        let stale = failure(&client, "undo", &json!({"expected_revision": other})).await;
        assert_eq!((&stale["error"], &stale["revision"]), (&json!("RevisionConflict"), &opened["revision"]), "a revision of the file opened before");
        other = opened["revision"].clone();
        draw(&client, 0).await;
        save(&client, json!({})).await;
    }
}

#[tokio::test]
async fn req_019_a_project_with_a_map_opens_and_saves_with_it_and_an_image_in_use_is_not_deleted() {
    let (folder, client) = folder_and_client().await;
    let file = folder.path().join(STAR);
    fs::write(&file, mapped()).expect("write");
    let opened = success(&client, "open_project", &json!({"path": STAR})).await;
    let maps = read_project(&file).expect("a project").maps().to_vec();
    let image = first_image(&opened)["id"].clone();
    let other = edit(&client, "add_image", json!({"name": "Moon", "width": 1, "height": 1, "palette": ["#00000000"]})).await;
    save(&client, json!({})).await;
    let error = refused(&client, "delete_image", json!({"image": image})).await;
    assert_eq!(error["error"], "InvalidReference", "{error}");
    assert!(message(&error).contains("is used on map Sky: 4 cells of layer Layer 1 (first at 0, 0)"), "{error}");
    edit(&client, "delete_image", json!({"image": other["image_id"]})).await;
    save(&client, json!({})).await;
    let saved = read_project(&file).expect("a project");
    assert_eq!((saved.maps(), saved.to_json().expect("JSON")), (&maps[..], fs::read_to_string(&file).expect("read")), "the map stays");
}

#[tokio::test]
async fn req_012_saving_goes_on_in_the_file_saved_last() {
    let (folder, client) = folder_and_client().await;
    create(&client).await;
    let error = refused(&client, "save_project", json!({})).await;
    assert_eq!(error["error"], "InvalidInput", "a new project has no file yet");
    assert!(message(&error).contains("path"), "it asks for one: {error}");
    save(&client, json!({"path": STAR})).await;
    let first = fs::read(folder.path().join(STAR)).expect("read");
    draw(&client, 0).await;
    assert_eq!(save(&client, json!({"path": "second.chiyogami.json"})).await["path"], "second.chiyogami.json", "saved under another name");
    draw(&client, 1).await;
    edit(&client, "set_pixels", json!({"layer": bottom(&project(&client).await), "x": 0, "y": 0, "rows": ["00"]})).await;
    assert_eq!(save(&client, json!({})).await["path"], "second.chiyogami.json", "the later file goes on");
    assert_eq!(fs::read(folder.path().join(STAR)).expect("read"), first, "the earlier one is left alone");
    let second = read_project(&folder.path().join("second.chiyogami.json")).expect("a project");
    assert_eq!(second.images()[0].pixels(editor_core::CelPosition::FIRST).expect("a layer"), [0, 1, 1, 1, 1, 1], "the last edit");
    assert_eq!(names(folder.path()), ["second.chiyogami.json", STAR], "no other files");
}

#[tokio::test]
async fn req_028_an_existing_file_is_replaced_only_on_request_and_a_deleted_one_is_made_again() {
    let (folder, client) = folder_and_client().await;
    let other = folder.path().join("other.chiyogami.json");
    fs::write(&other, "not even a project").expect("write");
    create(&client).await;
    draw(&client, 0).await;
    save(&client, json!({"path": STAR})).await;
    draw(&client, 1).await;
    edit(&client, "add_layer", json!({"above": bottom(&project(&client).await)})).await;
    let error = refused(&client, "save_project", json!({"path": "other.chiyogami.json"})).await;
    assert_eq!(error["error"], "FileExists", "{error}");
    assert!(["another path", "overwrite: true", "user"].iter().all(|way| message(&error).contains(way)), "what to do next: {error}");
    assert_eq!(fs::read(&other).expect("read"), b"not even a project", "the file is kept");
    fs::remove_file(folder.path().join(STAR)).expect("remove");
    save(&client, json!({})).await;
    assert_eq!(names(folder.path()), ["other.chiyogami.json", STAR], "the deleted file is made again");
    save(&client, json!({"path": "other.chiyogami.json", "overwrite": true})).await;
    assert_eq!(read_project(&other).expect("a project").images()[0].layers().len(), 2, "replaced on request");
}

#[tokio::test]
async fn req_028_opening_keeps_unsaved_changes_unless_told_to_discard_them() {
    let (folder, client) = folder_and_client().await;
    fs::write(folder.path().join(STAR), stored("Stored")).expect("write");
    create(&client).await;
    draw(&client, 0).await;
    let error = refused(&client, "open_project", json!({"path": STAR})).await;
    assert_eq!(error["error"], "UnsavedChanges", "{error}");
    assert!(["save_project", "discard_changes: true", "user"].iter().all(|way| message(&error).contains(way)), "what to do next: {error}");
    save(&client, json!({"path": "drawn.chiyogami.json"})).await;
    assert_eq!(success(&client, "open_project", &json!({"path": STAR})).await["name"], "Stored", "nothing is lost after saving");
}

#[tokio::test]
async fn req_028_a_file_that_cannot_be_opened_keeps_the_open_project() {
    let (folder, client) = folder_and_client().await;
    create(&client).await;
    draw(&client, 0).await;
    let at = |name: &str| folder.path().join(format!("{name}.chiyogami.json"));
    fs::write(at("broken"), "{").expect("write");
    fs::write(at("newer"), r#"{"schema_version":6}"#).expect("write");
    fs::write(at("large"), vec![b' '; LIMIT + 1]).expect("write");
    fs::create_dir(at("folder")).expect("a folder");
    for (name, error) in
        [("broken", "InvalidJson"), ("newer", "UnsupportedFormat"), ("large", "ResourceLimit"), ("folder", "FileAccess"), ("absent", "FileAccess")]
    {
        let refusal = refused(&client, "open_project", json!({"path": format!("{name}.chiyogami.json"), "discard_changes": true})).await;
        assert_eq!(refusal["error"], error, "{name}: {refusal}");
        assert!(message(&refusal).starts_with(&format!("{name}.chiyogami.json")), "the file is named as in the answers: {refusal}");
    }
}

#[tokio::test]
async fn req_028_only_project_files_in_existing_directories_are_used() {
    let (folder, client) = folder_and_client().await;
    create(&client).await;
    draw(&client, 0).await;
    fs::write(folder.path().join("notes.json"), "private notes").expect("write");
    for path in ["notes.json", "new.json", "star.chiyogami.json.bak", "STAR.CHIYOGAMI.JSON", "star", "", "."] {
        for tool in ["open_project", "save_project"] {
            let error = refused(&client, tool, forced(tool, path)).await;
            assert_eq!(error["error"], "FileAccess", "{tool} {path:?}: {error}");
            assert!(message(&error).contains(".chiyogami.json"), "the name to use: {error}");
            assert!(!message(&error).contains("private"), "no contents: {error}");
        }
    }
    let error = refused(&client, "save_project", forced("save_project", "missing/star.chiyogami.json")).await;
    assert_eq!(error["error"], "FileAccess", "no directories are made: {error}");
    assert_eq!(names(folder.path()), ["notes.json"], "nothing is written");
    fs::create_dir(folder.path().join("deep")).expect("a folder");
    let path = Path::new("deep").join(STAR);
    assert_eq!(save(&client, json!({"path": format!("deep/../deep/./{STAR}")})).await["path"], path.to_str().expect("UTF-8"), "a directory inside");
}

#[tokio::test]
async fn req_018_an_export_writes_the_sheet_of_the_command_line_and_leaves_the_session_as_it_was() {
    let (folder, client) = folder_and_client().await;
    create_walk(&client).await;
    let unsaved = project(&client).await;
    export(&client, json!({"path": "early.png"})).await;
    assert_eq!(project(&client).await, unsaved, "an export is no save: the project still has no file and has unsaved changes");
    save(&client, json!({"path": STAR})).await;
    let saved = read_project(&folder.path().join(STAR)).expect("a project");

    let beside = tempfile::tempdir().expect("a temporary directory");
    let place = Place { path: beside.path().join(WALK), name: WALK.into() };
    write_sheet(&place, &saved.images()[0].sheet(Some(2)).expect("a sheet"), Existing::Refuse).expect("what chiyogami export-sheet writes");
    let before = project(&client).await;
    let expected = json!({
        "revision": before["revision"], "path": WALK, "json_path": "walk.json",
        "width": 6, "height": 4, "columns": 2, "rows": 2, "frame_count": 3
    });
    assert_eq!(export(&client, json!({"path": WALK, "columns": 2})).await, expected, "where the sheet is and how it is laid out");
    for name in [WALK, "walk.json"] {
        assert_eq!(fs::read(folder.path().join(name)).expect("read"), fs::read(beside.path().join(name)).expect("read"), "{name}, byte for byte");
    }
    assert_eq!(project(&client).await, before, "the project, its history, its revision and its file");
    let wide = export(&client, json!({"path": "wide.png"})).await;
    assert_eq!((&wide["columns"], &wide["rows"]), (&json!(3), &json!(1)), "one row when the columns are left out");

    edit(&client, "add_color", json!({"rgba": "#FFFFFFFF"})).await;
    assert_eq!(save(&client, json!({})).await["path"], STAR, "saving goes on in the project file");
    edit(&client, "undo", json!({})).await;
    edit(&client, "undo", json!({})).await;
    assert_eq!(first_image(&project(&client).await)["ranges"], json!([]), "the step before the export can still be taken back");
    save(&client, json!({})).await;
    assert_eq!(names(folder.path()), ["early.json", "early.png", STAR, "walk.json", WALK, "wide.json", "wide.png"], "no other files");
}

#[tokio::test]
async fn req_028_a_sheet_replaces_either_file_only_when_this_call_asks_for_it() {
    let (folder, client) = folder_and_client().await;
    create_walk(&client).await;
    save(&client, json!({"path": STAR})).await;
    save(&client, json!({"path": STAR, "overwrite": true})).await;
    for taken in [&[WALK][..], &["walk.json"], &[WALK, "walk.json"]] {
        for name in taken {
            fs::write(folder.path().join(name), "mine").expect("write");
        }
        let before = contents(folder.path());
        for arguments in [json!({"path": WALK}), json!({"path": WALK, "overwrite": false})] {
            let error = refused(&client, "export_sheet", arguments).await;
            assert_eq!(error["error"], "FileExists", "{error}");
            assert!(taken.iter().all(|name| message(&error).contains(name)), "every file in the way: {error}");
            assert!(message(&error).ends_with("lose the existing contents"), "words that suit one file and two: {error}");
            assert!(["another path", "overwrite: true", "user"].iter().all(|way| message(&error).contains(way)), "what to do next: {error}");
            assert_eq!(contents(folder.path()), before, "both names stay as they were");
        }
        export(&client, json!({"path": WALK, "overwrite": true})).await;
        assert!(contents(folder.path()).iter().all(|(_, bytes)| bytes != b"mine"), "replaced on request");
        for name in [WALK, "walk.json"] {
            fs::remove_file(folder.path().join(name)).expect("remove");
        }
    }
}

#[tokio::test]
async fn req_028_a_sheet_never_replaces_a_project_whatever_its_name() {
    let (folder, client) = folder_and_client().await;
    create_walk(&client).await;
    for name in ["other.json", "fake.png", STAR] {
        fs::write(folder.path().join(name), stored("Other")).expect("write");
    }
    let before = contents(folder.path());
    for path in ["other.png", "fake.png", "star.chiyogami.png", "star.CHIYOGAMI.png", "new.chiyogami.png", STAR] {
        let error = refused(&client, "export_sheet", json!({"path": path, "overwrite": true})).await;
        assert_eq!(error["error"], "FileAccess", "{path}: {error}");
        assert!(message(&error).contains("another name") || message(&error).contains(".png"), "what to do next: {error}");
        assert_eq!(contents(folder.path()), before, "{path}: nothing changes");
    }
}

#[tokio::test]
async fn req_018_a_sheet_goes_only_to_png_names_in_existing_directories() {
    let (folder, client) = folder_and_client().await;
    create_walk(&client).await;
    fs::create_dir(folder.path().join("deep")).expect("a folder");
    fs::create_dir(folder.path().join("folder.png")).expect("a folder");
    for path in ["walk", "walk.PNG", "walk.png.bak", "walk.gif", ".png", "", ".", "deep/..", "deep"] {
        let error = refused(&client, "export_sheet", json!({"path": path, "overwrite": true})).await;
        assert_eq!(error["error"], "FileAccess", "{path:?}: {error}");
        assert!(message(&error).contains(".png"), "the name to use: {error}");
    }
    for path in ["folder.png", "missing/walk.png", "walk.png/walk.png"] {
        assert_eq!(refused(&client, "export_sheet", json!({"path": path, "overwrite": true})).await["error"], "FileAccess", "{path}");
    }
    for columns in [0, 4] {
        let error = refused(&client, "export_sheet", json!({"path": WALK, "columns": columns})).await;
        assert_eq!(error["error"], "InvalidInput", "{columns} columns for three frames: {error}");
    }
    assert_eq!(names(folder.path()), ["deep", "folder.png"], "nothing is written");
    let absolute = folder.path().join("deep/near.png");
    for (path, name) in [("deep/../deep/./walk.png", "deep/walk"), (absolute.to_str().expect("UTF-8"), "deep/near"), ("Walk.png", "Walk")] {
        let written = export(&client, json!({"path": path})).await;
        assert_eq!((&written["path"], &written["json_path"]), (&json!(format!("{name}.png")), &json!(format!("{name}.json"))), "counted from the directory");
        let json: Value = serde_json::from_slice(&fs::read(folder.path().join(format!("{name}.json"))).expect("read")).expect("JSON");
        assert_eq!(json["meta"]["image"], name.replace("deep/", "") + ".png", "the PNG beside it");
    }
}

#[tokio::test]
async fn req_018_a_sheet_keeps_the_limit_in_its_description() {
    let (folder, client) = folder_and_client().await;
    let created = success(&client, "create_project", &json!({"name": "Wide", "width": 1024, "height": 1, "palette": ["#00000000"]})).await;
    for _ in 0..4 {
        edit(&client, "add_frame", json!({"after": first_image(&created)["frames"][0]["id"]})).await;
    }
    assert_eq!(export(&client, json!({"path": WALK, "columns": 4})).await["width"], 4096, "exactly the limit");
    let before = contents(folder.path());
    let error = refused(&client, "export_sheet", json!({"path": WALK, "columns": 5, "overwrite": true})).await;
    assert_eq!(error["error"], "ResourceLimit", "{error}");
    assert!(message(&error).contains("use 4 columns"), "what to do next: {error}");
    assert_eq!(contents(folder.path()), before, "the sheet from before is kept");
    assert_eq!(export(&client, json!({"path": "auto.png"})).await["columns"], 4, "chosen to fit");
    let tools = client.list_all_tools().await.expect("list tools");
    let tool = tools.iter().find(|tool| tool.name == "export_sheet").expect("a listed tool");
    assert!(serde_json::to_string(tool).expect("JSON").contains("at most 4096 pixels on each side"), "the limit is stated");
}

#[tokio::test]
async fn req_028_without_an_allowed_directory_projects_are_only_kept_in_memory() {
    let client = connect(&[]).await;
    create(&client).await;
    draw(&client, 0).await;
    for (tool, path) in [("open_project", STAR), ("save_project", STAR), ("export_sheet", WALK), ("export_map", "town.tmj")] {
        let error = refused(&client, tool, forced(tool, path)).await;
        assert_eq!(error["error"], "FileAccess", "{error}");
        assert!(message(&error).contains("--dir"), "how the user allows it: {error}");
    }
}

#[test]
fn req_028_the_server_starts_only_with_one_directory_that_exists() {
    let folder = tempfile::tempdir().expect("a temporary directory");
    let file = folder.path().join("file");
    fs::write(&file, "").expect("write");
    let (folder, absent, file) = (folder.path(), folder.path().join("absent"), file.as_path());
    let flag = Path::new("--dir");
    for (arguments, reason) in [
        (vec![flag], "usage"),
        (vec![flag, folder, flag, folder], "usage"),
        (vec![flag, &absent], "absent"),
        (vec![flag, file], "not a directory"),
        (vec![flag, Path::new("")], "--dir"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_chiyogami-mcp")).args(&arguments).stdin(Stdio::null()).output().expect("run");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8");
        assert!(!output.status.success() && stderr.contains(reason), "{arguments:?}: {stderr}");
        assert_eq!(output.stdout, b"", "nothing is said to the client");
    }
}

fn forced(tool: &str, path: &str) -> Value {
    json!({"path": path, if tool == "open_project" { "discard_changes" } else { "overwrite" }: true})
}

#[cfg(unix)]
mod unix {
    use std::{
        collections::HashSet,
        fs::Permissions,
        os::unix::fs::{PermissionsExt, symlink},
        path::PathBuf,
    };

    use super::*;

    #[tokio::test]
    async fn req_028_nothing_outside_the_allowed_directory_is_opened_saved_or_revealed() {
        let place = tempfile::tempdir().expect("a temporary directory");
        let at = |name: &str| place.path().join(name);
        for folder in ["allowed", "outside", "allowed-too"] {
            fs::create_dir(at(folder)).expect("a folder");
            fs::write(at(folder).join("secret.chiyogami.json"), stored("Secret")).expect("write");
        }
        fs::remove_file(at("allowed/secret.chiyogami.json")).expect("remove");
        fs::write(at("outside/broken.chiyogami.json"), "secret text").expect("write");
        for target in ["secret", "broken", "absent"] {
            symlink(format!("../outside/{target}.chiyogami.json"), at(&format!("allowed/{target}.chiyogami.json"))).expect("a link");
        }
        symlink(at("outside"), at("allowed/away")).expect("a link");
        symlink(at("outside/absent"), at("allowed/nowhere")).expect("a link");
        let before = [names(&at("allowed")), names(&at("outside")), names(&at("allowed-too"))];

        let client = connect_to(&at("allowed")).await;
        create(&client).await;
        draw(&client, 0).await;
        let absolute = |name: &str| at(name).to_str().expect("UTF-8").to_owned();
        let paths = [
            "../outside/secret.chiyogami.json".to_owned(),
            "../outside/absent.chiyogami.json".to_owned(),
            "../absent/secret.chiyogami.json".to_owned(),
            absolute("outside/secret.chiyogami.json"),
            absolute("outside/absent.chiyogami.json"),
            absolute("allowed-too/secret.chiyogami.json"),
            absolute("allowed/../outside/secret.chiyogami.json"),
            "secret.chiyogami.json".to_owned(),
            "broken.chiyogami.json".to_owned(),
            "absent.chiyogami.json".to_owned(),
            "away/secret.chiyogami.json".to_owned(),
            "away/absent.chiyogami.json".to_owned(),
            "nowhere/secret.chiyogami.json".to_owned(),
        ];
        let mut reasons = HashSet::new();
        for path in &paths {
            for tool in ["open_project", "save_project"] {
                let error = refused(&client, tool, forced(tool, path)).await;
                assert_eq!(error["error"], "FileAccess", "{tool} {path}: {error}");
                reasons.insert(message(&error).replace(path, "PATH"));
            }
        }
        assert_eq!(reasons.len(), 1, "what exists outside cannot be told from the reasons: {reasons:?}");
        assert_eq!([names(&at("allowed")), names(&at("outside")), names(&at("allowed-too"))], before, "nothing is created");
        assert_eq!(fs::read_to_string(at("outside/secret.chiyogami.json")).expect("read"), stored("Secret"), "nothing is replaced");
        assert_eq!(fs::read_to_string(at("outside/broken.chiyogami.json")).expect("read"), "secret text", "nothing is replaced");
    }

    #[tokio::test]
    async fn req_028_a_sheet_never_leaves_the_allowed_directory_and_never_replaces_a_link() {
        let place = tempfile::tempdir().expect("a temporary directory");
        let at = |name: &str| place.path().join(name);
        for folder in ["allowed", "outside", "allowed-too"] {
            fs::create_dir(at(folder)).expect("a folder");
            fs::write(at(folder).join("taken.png"), "secret").expect("write");
        }
        for (target, link) in [
            ("../outside", "allowed/away"),
            ("../outside/absent", "allowed/nowhere"),
            ("../outside/taken.png", "allowed/there.png"),
            ("../outside/absent.png", "allowed/dangling.png"),
            ("taken.png", "allowed/near.png"),
            ("../outside/taken.png", "allowed/partner.json"),
        ] {
            symlink(target, at(link)).expect("a link");
        }
        let before = ["allowed", "outside", "allowed-too"].map(|folder| contents(&at(folder)));
        let client = connect_to(&at("allowed")).await;
        create_walk(&client).await;
        let absolute = |name: &str| at(name).to_str().expect("UTF-8").to_owned();
        let mut reasons = HashSet::new();
        for path in [
            "../outside/taken.png".to_owned(),
            "../outside/absent.png".to_owned(),
            "../absent/taken.png".to_owned(),
            absolute("outside/taken.png"),
            absolute("allowed-too/taken.png"),
            absolute("allowed/../outside/absent.png"),
            "away/taken.png".to_owned(),
            "away/absent.png".to_owned(),
            "nowhere/taken.png".to_owned(),
        ] {
            let error = refused(&client, "export_sheet", forced("export_sheet", &path)).await;
            assert_eq!(error["error"], "FileAccess", "{path}: {error}");
            reasons.insert(message(&error).replace(&path, "PATH"));
        }
        assert_eq!(reasons.len(), 1, "what exists outside cannot be told from the reasons: {reasons:?}");
        for (path, link) in [("there.png", "there.png"), ("dangling.png", "dangling.png"), ("near.png", "near.png"), ("partner.png", "partner.json")] {
            for arguments in [forced("export_sheet", path), json!({"path": path})] {
                let error = refused(&client, "export_sheet", arguments).await;
                assert_eq!(error["error"], "FileAccess", "{path}: {error}");
                assert_eq!(message(&error), format!("{link} is not a regular file; use another name"), "the same for every link");
            }
        }
        assert_eq!(["allowed", "outside", "allowed-too"].map(|folder| contents(&at(folder))), before, "nothing is created or replaced");
        assert_eq!(fs::read_link(at("allowed/near.png")).expect("still a link"), Path::new("taken.png"), "the link stays");
    }

    #[tokio::test]
    async fn req_028_a_sheet_that_cannot_be_written_is_refused_without_waiting_or_telling_the_place_of_the_directory() {
        let (folder, client) = folder_and_client().await;
        create_walk(&client).await;
        assert!(Command::new("mkfifo").arg(folder.path().join("pipe.json")).status().expect("mkfifo").success(), "a named pipe");
        let error = refused(&client, "export_sheet", forced("export_sheet", "pipe.png")).await;
        assert_eq!((&error["error"], message(&error)), (&json!("FileAccess"), "pipe.json is not a regular file; use another name"));
        fs::set_permissions(folder.path(), Permissions::from_mode(0o555)).expect("protect");
        let error = refused(&client, "export_sheet", forced("export_sheet", WALK)).await;
        fs::set_permissions(folder.path(), Permissions::from_mode(0o755)).expect("unprotect");
        assert_eq!(error["error"], "FileAccess", "{error}");
        assert!(message(&error).starts_with("walk.png: "), "the file is named as in the answers: {error}");
        assert!(!error.to_string().contains(folder.path().to_str().expect("UTF-8")), "the directory is not: {error}");
        export(&client, json!({"path": WALK})).await;
        assert_eq!(names(folder.path()), ["pipe.json", "walk.json", WALK], "nothing is left behind");
    }

    #[tokio::test]
    async fn req_028_a_file_without_permission_is_named_without_the_place_of_the_directory() {
        let (folder, client) = folder_and_client().await;
        let file = folder.path().join(STAR);
        fs::write(&file, stored("Star")).expect("write");
        create(&client).await;
        for (tool, path, protected) in [("open_project", &file, 0o000), ("save_project", &file, 0o444), ("save_project", &folder.path().to_owned(), 0o555)] {
            fs::set_permissions(path, Permissions::from_mode(protected)).expect("protect");
            let error = refused(&client, tool, forced(tool, STAR)).await;
            fs::set_permissions(path, Permissions::from_mode(0o755)).expect("unprotect");
            assert_eq!(error["error"], "FileAccess", "{tool}: {error}");
            assert!(message(&error).starts_with(&format!("{STAR}: ")), "the file is named as in the answers: {error}");
            assert!(!error.to_string().contains(folder.path().to_str().expect("UTF-8")), "the directory is not: {error}");
        }
    }

    #[tokio::test]
    async fn req_028_a_file_swapped_for_a_link_after_opening_is_not_followed_outside() {
        let (folder, client) = folder_and_client().await;
        let outside = tempfile::tempdir().expect("a temporary directory");
        let secret = outside.path().join(STAR);
        for file in [&secret, &folder.path().join(STAR)] {
            fs::write(file, stored("Star")).expect("write");
        }
        success(&client, "open_project", &json!({"path": STAR})).await;
        draw(&client, 0).await;
        fs::remove_file(folder.path().join(STAR)).expect("remove");
        symlink(&secret, folder.path().join(STAR)).expect("a link");
        for arguments in [json!({}), json!({"overwrite": true})] {
            assert_eq!(refused(&client, "save_project", arguments).await["error"], "FileAccess", "it leads outside now");
        }
        assert_eq!(fs::read_to_string(&secret).expect("read"), stored("Star"), "kept");
    }

    #[tokio::test]
    async fn req_028_links_inside_the_allowed_directory_stay_links() {
        let place = tempfile::tempdir().expect("a temporary directory");
        let at = |name: &str| place.path().join(name);
        fs::create_dir_all(at("real/deep")).expect("folders");
        symlink("real", at("allowed")).expect("a link");
        fs::write(at("real/deep").join(STAR), stored("Star")).expect("write");
        fs::write(at("real/notes.txt"), "private").expect("write");
        symlink(format!("deep/{STAR}"), at("real/near.chiyogami.json")).expect("a link");
        symlink("deep", at("real/short")).expect("a link");
        symlink("notes.txt", at("real/disguised.chiyogami.json")).expect("a link");

        let client = connect_to(&at("allowed")).await;
        let target = format!("deep/{STAR}");
        let absolute = |path: PathBuf| path.to_str().expect("UTF-8").to_owned();
        for path in ["near.chiyogami.json".to_owned(), format!("short/{STAR}"), absolute(at("allowed").join(&target)), absolute(at("real").join(&target))] {
            assert_eq!(success(&client, "open_project", &json!({"path": path})).await["path"], target.as_str(), "{path} names the real file");
            edit(&client, "add_layer", json!({"above": bottom(&project(&client).await)})).await;
            save(&client, json!({})).await;
            edit(&client, "undo", json!({})).await;
            save(&client, json!({"path": path})).await;
        }
        assert_eq!(fs::read_link(at("real/near.chiyogami.json")).expect("still a link"), Path::new(&target), "the link stays");
        for tool in ["open_project", "save_project"] {
            let error = refused(&client, tool, forced(tool, "disguised.chiyogami.json")).await;
            assert_eq!(error["error"], "FileAccess", "a link does not turn another file into a project: {error}");
        }
        assert_eq!(fs::read_to_string(at("real/notes.txt")).expect("read"), "private", "kept");
    }

    #[tokio::test]
    async fn req_028_pipes_and_links_without_a_file_are_refused_without_waiting() {
        let (folder, client) = folder_and_client().await;
        let at = |name: &str| folder.path().join(format!("{name}.chiyogami.json"));
        create(&client).await;
        draw(&client, 0).await;
        assert!(Command::new("mkfifo").arg(at("pipe")).status().expect("mkfifo").success(), "a named pipe");
        symlink("missing.chiyogami.json", at("dangling")).expect("a link");
        symlink("circle.chiyogami.json", at("circle")).expect("a link");
        for name in ["pipe", "dangling", "circle"] {
            for tool in ["open_project", "save_project"] {
                let error = refused(&client, tool, forced(tool, &format!("{name}.chiyogami.json"))).await;
                assert_eq!(error["error"], "FileAccess", "{tool} {name}: {error}");
            }
            let plain = refused(&client, "save_project", json!({"path": format!("{name}.chiyogami.json")})).await;
            assert_eq!(plain["error"], "FileAccess", "{name}: {plain}");
        }
        save(&client, json!({"path": STAR})).await;
        draw(&client, 0).await;
        edit(&client, "add_color", json!({"rgba": "#FFFFFFFF"})).await;
        fs::remove_file(folder.path().join(STAR)).expect("remove");
        assert!(Command::new("mkfifo").arg(folder.path().join(STAR)).status().expect("mkfifo").success(), "a pipe in place of the file");
        assert_eq!(refused(&client, "save_project", json!({})).await["error"], "FileAccess", "comparing does not wait either");
        assert_eq!(names(folder.path()).len(), 4, "nothing is created");
    }
}
