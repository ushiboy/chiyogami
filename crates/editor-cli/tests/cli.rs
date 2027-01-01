#![cfg(test)]

#[path = "../../editor-core/tests/common/ids.rs"]
mod ids;
#[path = "../../editor-core/tests/common/patch.rs"]
mod patching;

use std::{
    fs,
    io::{Write, pipe},
    path::Path,
    process::{Command, Output, Stdio},
};

use editor_core::{Editor, NewImage, Project};
use ids::{known_ids, known_project};
use patching::apply_patch;
use serde_json::{Value, json};
use tempfile::TempDir;

const LIMIT: usize = 16 * 1024 * 1024;
const PROJECT: &str = "hero.chiyogami.json";
const FILL: &str = r#"{"op":"flood_fill","layer":"layer-1","at":[0,0],"color":1}"#;

fn command(directory: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_chiyogami"));
    command.current_dir(directory).args(arguments).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

fn run(directory: &Path, arguments: &[&str]) -> Output {
    command(directory, arguments).output().expect("run chiyogami")
}

fn run_with_input(directory: &Path, arguments: &[&str], input: &[u8]) -> Output {
    let mut child = command(directory, arguments).stdin(Stdio::piped()).spawn().expect("start chiyogami");
    let sent = child.stdin.take().expect("standard input").write_all(input);
    assert!(sent.is_ok() || input.len() > LIMIT, "only an oversized input may stay unread");
    child.wait_with_output().expect("finish")
}

fn without_reader() -> Stdio {
    let (_, writer) = pipe().expect("a pipe");
    writer.into()
}

fn success(output: &Output) -> Value {
    assert_eq!((output.status.code(), String::from_utf8_lossy(&output.stderr).as_ref()), (Some(0), ""), "success is silent on standard error");
    result(output)
}

fn failure(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(1), "a failed command");
    let result = result(output);
    let message = result["message"].as_str().expect("a message");
    let number = result["operation"].as_u64().map(|number| format!("operation {number} (counting from 0): ")).unwrap_or_default();
    assert_eq!(String::from_utf8_lossy(&output.stderr), format!("error: {number}{message}\n"), "the same reason for people");
    result
}

fn result(output: &Output) -> Value {
    let text = str::from_utf8(&output.stdout).expect("UTF-8");
    assert_eq!((text.lines().count(), text.ends_with('\n')), (1, true), "one line: {text}");
    serde_json::from_str(text).expect("JSON")
}

fn workspace() -> TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::write(directory.path().join(PROJECT), project(2, 1).to_json().expect("save")).expect("write");
    directory
}

fn project(width: u32, height: u32) -> Project {
    let mut editor = Editor::new(Project::new("Hero").expect("a project"));
    editor
        .add_image(NewImage { name: "Image 1", width, height, colors: &[[0; 4], [0x1D, 0x2B, 0x53, 0xFF]], id: None, layer: None, frame: None })
        .expect("first image");
    known_project(editor.project())
}

fn names(directory: &TempDir) -> Vec<String> {
    let mut names: Vec<_> =
        fs::read_dir(directory.path()).expect("list").map(|entry| entry.expect("entry").file_name().into_string().expect("UTF-8")).collect();
    names.sort();
    names
}

fn patch(operations: &[&str]) -> Vec<u8> {
    known_ids(&format!(r#"{{"operations":[{}]}}"#, operations.join(","))).into_bytes()
}

#[test]
fn req_015_validate_prints_the_project_as_json() {
    let directory = workspace();
    let output = run(directory.path(), &["validate", PROJECT]);
    assert_eq!(
        success(&output),
        json!({
            "name": "Hero",
            "images": [{
                "id": known_ids("image-1"), "name": "Image 1", "width": 2, "height": 1, "palette": ["#00000000", "#1D2B53FF"],
                "frames": [{"id": known_ids("frame-1"), "duration_ms": 100}],
                "ranges": [],
                "layers": [{"id": known_ids("layer-1"), "name": "Layer 1", "visible": true, "locked": false}]
            }]
        }),
        "the summary"
    );
}

#[test]
fn req_015_validate_refuses_missing_broken_and_oversized_projects() {
    let directory = workspace();
    fs::write(directory.path().join("broken"), "{").expect("write");
    let mut json = project(2, 1).to_json().expect("save").into_bytes();
    json.resize(LIMIT, b' ');
    fs::write(directory.path().join("full"), &json).expect("write");
    json.push(b' ');
    fs::write(directory.path().join("over"), &json).expect("write");
    success(&run(directory.path(), &["validate", "full"]));
    for (name, error) in [("absent", "FileAccess"), (".", "FileAccess"), ("broken", "InvalidJson"), ("over", "ResourceLimit")] {
        assert_eq!(failure(&run(directory.path(), &["validate", name]))["error"], error, "{name}");
    }
}

#[test]
fn req_015_apply_writes_the_patched_project_from_a_file_or_standard_input() {
    let directory = workspace();
    let operations = patch(&[
        r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#,
        r#"{"op":"add_frame","after":"frame-1","id":"frame-2"}"#,
        r#"{"op":"flood_fill","frame":"frame-2","layer":"layer-2","at":[0,0],"color":1}"#,
        r#"{"op":"update_frame","frame":"frame-2","change":{"duration_ms":80}}"#,
        r#"{"op":"update_frame","frame":"frame-2","change":{"position":0}}"#,
        r#"{"op":"set_range","name":"walk","from":"frame-2","to":"frame-1"}"#,
        r#"{"op":"set_range","name":"stand","from":"frame-1","to":"frame-1"}"#,
        r#"{"op":"set_range","previous_name":"walk","name":"run","from":"frame-2","to":"frame-2"}"#,
        r#"{"op":"delete_range","name":"stand"}"#,
    ]);
    fs::write(directory.path().join("patch.json"), &operations).expect("write");
    let expected = apply_patch(project(2, 1), &operations).expect("a valid patch").project().to_json().expect("save");
    assert!(expected.contains(r#""ranges":[{"name":"run","#), "the ranges of the last operations: {expected}");
    let from_file = run(directory.path(), &["apply", PROJECT, "--patch", "patch.json", "--output", "file"]);
    let from_input = run_with_input(directory.path(), &["apply", PROJECT, "--patch", "-", "--output", "input"], &operations);
    for (output, name) in [(from_file, "file"), (from_input, "input")] {
        assert_eq!(success(&output), json!({"output": name}), "the written file");
        assert_eq!(fs::read_to_string(directory.path().join(name)).expect("read"), expected, "{name}");
    }
}

#[test]
fn req_015_a_failed_patch_writes_no_output_file_and_exits_with_one() {
    let directory = workspace();
    let before = fs::read(directory.path().join(PROJECT)).expect("read");
    let missing = r#"{"op":"delete_layer","layer":"layer-9"}"#;
    for (operations, expected) in [
        (patch(&[FILL, missing]), json!(["InvalidReference", 1])),
        (patch(&[FILL, FILL, r#"{"op":"flood_fill"}"#]), json!(["InvalidInput", 2])),
        (b"{".to_vec(), json!(["InvalidInput", null])),
    ] {
        for destination in [&["out"][..], &[PROJECT, "--force"]] {
            let output = run_with_input(directory.path(), &[&["apply", PROJECT, "--patch", "-", "--output"], destination].concat(), &operations);
            let result = failure(&output);
            assert_eq!(json!([result["error"], result["operation"]]), expected, "{}", String::from_utf8_lossy(&operations));
            assert_eq!(names(&directory), [PROJECT], "no output and no temporary file");
            assert_eq!(fs::read(directory.path().join(PROJECT)).expect("read"), before, "the input is kept even when it is the output");
        }
    }
}

#[test]
fn req_015_an_existing_output_needs_force_even_when_it_is_the_input() {
    let directory = workspace();
    let path = directory.path().join(PROJECT);
    let before = fs::read(&path).expect("read");
    let arguments = ["apply", PROJECT, "--patch", "-", "--output", PROJECT];
    let refused = failure(&run_with_input(directory.path(), &arguments, &patch(&[FILL])));
    assert_eq!(refused, json!({"error": "FileExists", "message": format!("{PROJECT} already exists; pass --force to overwrite")}), "the way out");
    assert_eq!(fs::read(&path).expect("read"), before, "the input is kept");
    success(&run_with_input(directory.path(), &[&arguments[..], &["--force"]].concat(), &patch(&[FILL])));
    let written = Project::from_json(fs::read(&path).expect("read")).expect("a project");
    assert_eq!(written.images()[0].pixels(editor_core::CelPosition::FIRST), Some(&[1, 1][..]), "the input is replaced in place");
}

#[test]
fn req_027_a_patch_from_standard_input_stops_at_the_byte_limit() {
    let directory = workspace();
    let arguments = ["apply", PROJECT, "--patch", "-", "--output"];
    let mut operations = patch(&[FILL]);
    operations.resize(LIMIT, b' ');
    success(&run_with_input(directory.path(), &[&arguments[..], &["full"]].concat(), &operations));
    operations.resize(2 * LIMIT, b' ');
    let refused = failure(&run_with_input(directory.path(), &[&arguments[..], &["over"]].concat(), &operations));
    assert_eq!(refused, json!({"error": "ResourceLimit", "message": "standard input: the input exceeds a resource limit"}), "which input is too large");
    assert_eq!(names(&directory), ["full", PROJECT], "no output");
}

#[test]
fn req_007_export_writes_the_png_of_the_visible_layers() {
    let directory = workspace();
    assert_eq!(success(&run(directory.path(), &["export", PROJECT, "--output", "hero.png"])), json!({"output": "hero.png"}), "the written file");
    assert_eq!(fs::read(directory.path().join("hero.png")).expect("read"), project(2, 1).images()[0].to_png(0).expect("encode"), "the core's PNG");
    assert_eq!(failure(&run(directory.path(), &["export", PROJECT, "--output", "hero.png"]))["error"], "FileExists", "the same rule as for projects");
}

#[test]
fn req_017_export_writes_the_listed_frame_and_refuses_an_unknown_or_missing_id_before_writing() {
    let (directory, project) = sheet_workspace();
    let export = |frame: &[&str]| run(directory.path(), &[&["export", PROJECT, "--force", "--output", "hero.png"], frame].concat());
    let unknown = known_ids("layer-1");
    for (frame, code, reason) in [(&["--frame", &unknown][..], "InvalidReference", unknown.as_str()), (&[], "InvalidInput", "pass frame")] {
        let error = failure(&export(frame));
        assert_eq!(error["error"], code);
        assert!(error["message"].as_str().expect("message").contains(reason));
        assert_eq!(names(&directory), [PROJECT]);
    }
    for (index, id) in ["frame-1", "frame-2"].into_iter().enumerate() {
        success(&export(&["--frame", &known_ids(id)]));
        assert_eq!(fs::read(directory.path().join("hero.png")).expect("read"), project.images()[0].to_png(index).expect("encode"), "{id}");
    }
}

fn sheet_workspace() -> (TempDir, Project) {
    let project = apply_patch(
        project(2, 1),
        patch(&[FILL, r#"{"op":"add_frame","after":"frame-1","id":"frame-2"}"#, r#"{"op":"set_range","name":"歩く \"1\"","from":"frame-1","to":"frame-2"}"#]),
    )
    .expect("a valid patch")
    .project()
    .clone();
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::write(directory.path().join(PROJECT), project.to_json().expect("save")).expect("write");
    (directory, project)
}

#[test]
fn req_018_export_sheet_writes_the_png_and_its_coordinates_with_or_without_columns() {
    let (directory, project) = sheet_workspace();
    for (columns, arguments) in [(None, &[][..]), (Some(1), &["--columns", "1"]), (Some(2), &["--columns", "2"])] {
        let output = run(directory.path(), &[&["export-sheet", PROJECT, "--output", "walk.png", "--force"], arguments].concat());
        assert_eq!(success(&output), json!({"output": "walk.png", "json": "walk.json"}), "the written files");
        let sheet = project.images()[0].sheet(columns).expect("a sheet");
        assert_eq!(fs::read(directory.path().join("walk.png")).expect("read"), sheet.to_png().expect("PNG"), "{columns:?}");
        assert_eq!(fs::read_to_string(directory.path().join("walk.json")).expect("read"), sheet.to_json("walk.png").expect("JSON"), "{columns:?}");
    }
    assert_eq!(names(&directory), [PROJECT, "walk.json", "walk.png"]);
}

#[test]
fn req_015_images_are_added_renamed_and_deleted_by_a_patch_and_exported_by_id() {
    let directory = workspace();
    let operations = patch(&[
        r#"{"op":"rename_project","name":"Forest"}"#,
        r##"{"op":"add_image","name":"Tree","width":3,"height":1,"palette":["#00000000","#00FF00FF"],"id":"image-2","layer_id":"layer-2","frame_id":"frame-2"}"##,
        r#"{"op":"flood_fill","layer":"layer-2","at":[0,0],"color":1}"#,
        r#"{"op":"rename_image","image":"image-2","name":"Oak"}"#,
    ]);
    let apply = |project: &str, operations: &[u8]| run_with_input(directory.path(), &["apply", project, "--patch", "-", "--output", "town"], operations);
    success(&apply(PROJECT, &operations));
    let validated = success(&run(directory.path(), &["validate", "town"]));
    let images = validated["images"].clone();
    assert_eq!(validated["name"], "Forest");
    assert_eq!(json!([images[0]["name"], images[1]["name"], images[1]["id"]]), json!(["Image 1", "Oak", known_ids("image-2")]));

    let forest = apply_patch(project(2, 1), &operations).expect("a valid patch");
    let oak = &forest.project().images()[1];
    let [first, second, frame] = ["image-1", "image-2", "frame-2"].map(known_ids);
    let export = |tool: &str, arguments: &[&str]| run(directory.path(), &[&[tool, "town", "--force", "--output", "oak.png"], arguments].concat());
    for arguments in [&["--image", &second][..], &["--frame", &frame], &["--image", &second, "--frame", &frame]] {
        success(&export("export", arguments));
        assert_eq!(fs::read(directory.path().join("oak.png")).expect("read"), oak.to_png(0).expect("encode"), "{arguments:?}");
    }
    success(&export("export-sheet", &["--image", &second]));
    let sheet = oak.sheet(None).expect("a sheet");
    assert_eq!(fs::read(directory.path().join("oak.png")).expect("read"), sheet.to_png().expect("PNG"));
    assert_eq!(fs::read_to_string(directory.path().join("oak.json")).expect("read"), sheet.to_json("oak.png").expect("JSON"));

    for name in ["oak.png", "oak.json"] {
        fs::remove_file(directory.path().join(name)).expect("remove");
    }
    for (tool, arguments, code, reason) in [
        ("export", &[][..], "InvalidInput", "pass image"),
        ("export-sheet", &[], "InvalidInput", "validate"),
        ("export", &["--image", &first, "--frame", &frame], "InvalidReference", &second),
        ("export-sheet", &["--image", &frame], "InvalidReference", "no image has the ID"),
    ] {
        let error = failure(&export(tool, arguments));
        assert_eq!(error["error"], code, "{tool} {arguments:?}");
        assert!(error["message"].as_str().expect("message").contains(reason), "{error}");
    }
    assert_eq!(names(&directory), [PROJECT, "town"], "nothing is written");
    let discard = patch(&[r#"{"op":"delete_image","image":"image-2","discard_changes":true}"#]);
    assert_eq!(failure(&apply("town", &discard))["error"], "InvalidInput", "only the server keeps unsaved changes");
    success(&run_with_input(directory.path(), &["apply", "town", "--patch", "-", "--output", "one"], &patch(&[r#"{"op":"delete_image","image":"image-1"}"#])));
    assert_eq!(success(&run(directory.path(), &["validate", "one"]))["images"].as_array().map(Vec::len), Some(1));
    success(&run_with_input(directory.path(), &["apply", "one", "--patch", "-", "--output", "empty"], &patch(&[r#"{"op":"delete_image","image":"image-2"}"#])));
    assert_eq!(success(&run(directory.path(), &["validate", "empty"])), json!({"name": "Forest", "images": []}));
    for arguments in
        [&["check", "empty", "--console", "nes"][..], &["export", "empty", "--output", "none.png"], &["export-sheet", "empty", "--output", "none.png"]]
    {
        let error = failure(&run(directory.path(), arguments));
        assert_eq!(error["error"], "InvalidInput", "{arguments:?}: {error}");
        let message = error["message"].as_str().expect("message");
        assert!(message.contains("the project has no image") && message.contains("add_image"), "{arguments:?}: {error}");
    }
    let add = patch(&[r##"{"op":"add_image","name":"Fresh","width":2,"height":1,"palette":["#00000000","#FFFFFFFF"],"id":"image-1"}"##]);
    success(&run_with_input(directory.path(), &["apply", "empty", "--patch", "-", "--output", "added"], &add));
    let added = success(&run(directory.path(), &["validate", "added"]))["images"].clone();
    assert_eq!(json!([added.as_array().map(Vec::len), added[0]["name"], added[0]["id"]]), json!([1, "Fresh", known_ids("image-1")]));
}

#[test]
fn req_015_a_patch_cuts_an_image_adds_a_map_and_places_tiles_that_validate_lists() {
    let directory = workspace();
    let apply =
        |operations: &[&str], output: &str| run_with_input(directory.path(), &["apply", PROJECT, "--patch", "-", "--output", output], &patch(operations));
    let cut = r#"{"op":"set_tile_size","image":"image-1","tile_size":[1,1]}"#;
    let add = r#"{"op":"add_map","name":"Village","width":3,"height":2,"tile_size":[1,1],"id":"map-1","layer_id":"layer-3"}"#;
    let operations = [
        cut,
        add,
        r#"{"op":"set_tiles","layer":"layer-3","x":0,"y":0,"rows":[[1,2]],"width":3,"height":2}"#,
        r#"{"op":"set_tiles","layer":"layer-3","x":1,"y":1,"rows":[[0,null]]}"#,
        r#"{"op":"copy_region","layer":"layer-3","x":1,"y":0,"width":1,"height":2,"to":[2,0],"erase_source":true}"#,
        r#"{"op":"add_layer","above":"layer-3"}"#,
        r#"{"op":"rename_map","map":"map-1","name":"Harbor"}"#,
    ];
    success(&apply(&operations, "town"));
    let town = Project::from_json(fs::read(directory.path().join("town")).expect("read")).expect("a project");
    assert_eq!(town.maps()[0].cells(0), Some(&[1, 0, 2, 1, 0, 1][..]));
    let listed = success(&run(directory.path(), &["validate", "town"]));
    assert_eq!(json!([listed["maps"][0]["name"], listed["maps"][0]["layers"].as_array().map(Vec::len)]), json!(["Harbor", 2]));
    assert_eq!(listed["images"][0]["tiles"], json!({"first": 1, "columns": 2, "count": 2, "tile_size": [1, 1]}));
    let error = failure(&apply(&[cut, add, r#"{"op":"set_tiles","layer":"layer-3","x":2,"y":1,"rows":[[9]]}"#], "refused"));
    assert_eq!(json!([error["error"], error["operation"]]), json!(["InvalidReference", 2]));
    assert!(error["message"].as_str().expect("message").contains("the tile 9 for [2, 1]"), "{error}");
    assert_eq!(names(&directory), [PROJECT, "town"], "nothing else is written");
}

#[test]
fn req_010_and_017_a_patch_names_a_layer_and_times_a_frame_as_it_adds_them() {
    let directory = workspace();
    let apply =
        |operations: &[&str], output: &str| run_with_input(directory.path(), &["apply", PROJECT, "--patch", "-", "--output", output], &patch(operations));
    let layer = r#"{"op":"add_layer","above":"layer-1","name":"Sky"}"#;
    success(&apply(&[layer, r#"{"op":"add_frame","after":"frame-1","duplicate":true,"duration_ms":80}"#], "added"));
    let listed = success(&run(directory.path(), &["validate", "added"]));
    let image = &listed["images"][0];
    assert_eq!(json!([image["layers"][1]["name"], image["frames"][1]["duration_ms"]]), json!(["Sky", 80]));
    for (operation, kind) in [
        (r#"{"op":"add_layer","above":"layer-1","name":""}"#, "InvalidLayerName"),
        (r#"{"op":"add_frame","after":"frame-1","duration_ms":60001}"#, "InvalidInput"),
    ] {
        let error = failure(&apply(&[layer, operation], "refused"));
        assert_eq!(json!([error["error"], error["operation"]]), json!([kind, 1]));
    }
    assert_eq!(names(&directory), ["added", PROJECT], "nothing else is written");
}

#[test]
fn req_020_a_patch_keeps_the_maps_and_an_image_in_use() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let block = include_str!("../../../docs/file-format.md").split("```json\n").nth(1).expect("the JSON example");
    let project = Project::from_json(block.split_once("\n```").expect("the end of the example").0).expect("a project with a map");
    fs::write(directory.path().join(PROJECT), project.to_json().expect("save")).expect("write");
    let apply = |operation: &str| run_with_input(directory.path(), &["apply", PROJECT, "--patch", "-", "--output", PROJECT, "--force"], &patch(&[operation]));
    success(&apply(r#"{"op":"add_layer","above":"layer-1","id":"layer-9"}"#));
    let written = Project::from_json(fs::read(directory.path().join(PROJECT)).expect("read")).expect("a project");
    assert_eq!((written.maps(), written.images()[0].tiles()), (project.maps(), project.images()[0].tiles()));
    let error = failure(&apply(r#"{"op":"delete_image","image":"image-1"}"#));
    assert_eq!(error["error"], "InvalidReference", "also for the only image");
    assert!(error["message"].as_str().expect("message").contains("is used on map Sky"), "{error}");
}

#[test]
fn req_022_check_prints_the_notices_of_an_image_and_succeeds_with_them() {
    let directory = workspace();
    let operations = patch(&[
        r##"{"op":"add_image","name":"Tree","width":2,"height":1,"palette":["#00000000","#3F8740FF"],"id":"image-2","layer_id":"layer-2","frame_id":"frame-2"}"##,
        r#"{"op":"flood_fill","layer":"layer-2","at":[0,0],"color":1}"#,
    ]);
    success(&run_with_input(directory.path(), &["apply", PROJECT, "--patch", "-", "--output", "town"], &operations));
    let check_for = |console: &str, arguments: &[&str]| run(directory.path(), &[&["check", "town", "--console", console], arguments].concat());
    let check = |arguments: &[&str]| check_for("nes", arguments);
    let [image, frame] = ["image-2", "frame-2"].map(known_ids);
    for arguments in [&["--image", &image][..], &["--frame", &frame], &["--image", &image, "--frame", &frame]] {
        let mut notices = success(&check(arguments));
        assert!(notices.as_object_mut().and_then(|notices| notices.remove("revision")).is_some(), "as get_project tells it");
        let expected = json!({
            "tile_limit": 4, "wrong_colors": [{"color": "#3F8740FF", "nearest": "#008100FF"}], "more_colors": 0, "crowded_tiles": [], "more_tiles": 0
        });
        assert_eq!(notices, expected, "{arguments:?}");
    }
    assert_eq!(success(&check_for("snes", &["--image", &image]))["tile_limit"], 16, "the console that was asked for");
    let refusal = failure(&check(&[]));
    assert!(refusal["message"].as_str().is_some_and(|message| message.contains("pass image")), "{refusal}");
    let refusal = failure(&check(&["--image", &image, "--frame", &known_ids("frame-1")]));
    assert_eq!(refusal["error"], "InvalidReference", "a frame of another image");
}

#[test]
fn req_018_export_sheet_accepts_a_project_of_one_frame() {
    let directory = workspace();
    success(&run(directory.path(), &["export-sheet", PROJECT, "--output", "hero.png"]));
    assert_eq!(names(&directory), [PROJECT, "hero.json", "hero.png"]);
}

#[test]
fn req_018_export_sheet_refuses_columns_out_of_range_before_writing() {
    let (directory, _) = sheet_workspace();
    for (columns, code) in [("0", 1), ("3", 1), ("-1", 2), ("1.5", 2), ("4294967296", 2)] {
        let output = run(directory.path(), &["export-sheet", PROJECT, &format!("--columns={columns}"), "--output", "walk.png"]);
        assert_eq!(output.status.code(), Some(code), "{columns}");
        if code == 1 {
            assert_eq!(failure(&output)["error"], "InvalidInput");
        }
    }
    assert_eq!(names(&directory), [PROJECT], "nothing is written");
}

#[test]
fn req_018_export_sheet_needs_force_for_either_file_and_never_replaces_a_project() {
    let (directory, _) = sheet_workspace();
    for (taken, message) in [("walk.json", "walk.json already exists"), ("walk.png", "walk.png and walk.json already exist")] {
        fs::write(directory.path().join(taken), "old").expect("write");
        let before = names(&directory);
        let refused = failure(&run(directory.path(), &["export-sheet", PROJECT, "--output", "walk.png"]));
        assert_eq!(refused, json!({"error": "FileExists", "message": format!("{message}; pass --force to overwrite")}), "the way out");
        assert_eq!(names(&directory), before, "no PNG without its coordinates");
    }
    success(&run(directory.path(), &["export-sheet", PROJECT, "--output", "walk.png", "--force"]));

    let project = fs::read(directory.path().join(PROJECT)).expect("read");
    fs::write(directory.path().join("run.json"), &project).expect("write");
    for (input, output) in [(PROJECT, "hero.chiyogami.png"), ("run.json", "run.png"), (PROJECT, "run.png"), ("run.json", "run.json")] {
        let refused = failure(&run(directory.path(), &["export-sheet", input, "--output", output, "--force"]));
        assert_eq!(refused["error"], "FileAccess", "{input} to {output}: {refused}");
        assert_eq!(names(&directory), [PROJECT, "run.json", "walk.json", "walk.png"], "{input} to {output}");
        for name in [PROJECT, "run.json"] {
            assert_eq!(fs::read(directory.path().join(name)).expect("read"), project, "{name} is kept");
        }
    }
}

#[test]
fn req_021_export_map_writes_the_map_and_its_pictures_by_id_and_needs_force_for_any_of_them() {
    let directory = workspace();
    let add =
        |map: &str, layer: &str| format!(r#"{{"op":"add_map","name":"Village","width":2,"height":1,"tile_size":[1,1],"id":"{map}","layer_id":"{layer}"}}"#);
    let operations = [
        r#"{"op":"set_tile_size","image":"image-1","tile_size":[1,1]}"#,
        &add("map-1", "layer-3"),
        r#"{"op":"set_tiles","layer":"layer-3","x":0,"y":0,"rows":[[2,1]]}"#,
    ];
    let project = project(2, 1);
    let one = apply_patch(project.clone(), patch(&operations)).expect("a valid patch");
    let two = apply_patch(one.project().clone(), patch(&[&add("map-2", "layer-4")])).expect("a valid patch");
    let export = |project: &Project, arguments: &[&str]| {
        fs::write(directory.path().join(PROJECT), project.to_json().expect("save")).expect("write");
        run(directory.path(), &[&["export-map", PROJECT, "--output", "town.tmj"], arguments].concat())
    };
    for (project, arguments, code, reason) in [
        (&project, &[][..], "InvalidInput", "the project has no map"),
        (two.project(), &[], "InvalidInput", "the project has 2 maps; pass map, an ID from get_project or validate"),
        (two.project(), &["--map", &known_ids("image-1")], "InvalidReference", "no map has the ID"),
    ] {
        let error = failure(&export(project, arguments));
        assert_eq!(error["error"], code);
        assert!(error["message"].as_str().expect("message").contains(reason), "{error}");
        assert_eq!(names(&directory), [PROJECT], "nothing is written");
    }
    let first = known_ids("map-1");
    for (project, arguments) in [(one.project(), &[][..]), (two.project(), &["--map", &first, "--force"])] {
        assert_eq!(success(&export(project, arguments)), json!({"output": "town.tmj", "images": ["town.png", "town-tiles-1.png"]}));
        let map = project.map_export(0).expect("an export");
        for (name, contents) in map.file_names("town").iter().zip(map.contents("town").expect("contents")) {
            assert_eq!(fs::read(directory.path().join(name)).expect("read"), contents, "{name}");
        }
        assert_eq!(names(&directory), [PROJECT, "town-tiles-1.png", "town.png", "town.tmj"]);
    }
    fs::remove_file(directory.path().join("town.tmj")).expect("remove");
    let refused = failure(&export(one.project(), &[]));
    assert_eq!(refused, json!({"error": "FileExists", "message": "town.png and town-tiles-1.png already exist; pass --force to overwrite"}));
    assert_eq!(names(&directory), [PROJECT, "town-tiles-1.png", "town.png"], "no map without its pictures");
}

#[test]
fn req_015_a_usage_error_exits_with_two_and_leaves_standard_output_empty() {
    let directory = workspace();
    for arguments in [
        &[][..],
        &["paint"],
        &["apply", PROJECT, "--output", "out"],
        &["export", PROJECT],
        &["export-sheet", PROJECT],
        &["export-map", PROJECT],
        &["validate", PROJECT, "--force"],
        &["check", PROJECT],
        &["check", PROJECT, "--console", "mega_drive"],
    ] {
        let output = run(directory.path(), arguments);
        assert_eq!((output.status.code(), output.stdout.is_empty(), output.stderr.is_empty()), (Some(2), true, false), "{arguments:?}");
    }
    assert_eq!(names(&directory), [PROJECT], "nothing is written");
}

#[test]
fn req_015_the_version_is_printed_on_request() {
    let directory = workspace();
    for flag in ["--version", "-V"] {
        let output = run(directory.path(), &[flag]);
        let text = String::from_utf8_lossy(&output.stdout);
        assert_eq!((output.status.code(), text.as_ref()), (Some(0), concat!("chiyogami ", env!("CARGO_PKG_VERSION"), "\n")), "{flag}");
    }
}

#[test]
fn req_015_control_characters_never_reach_the_terminal() {
    let directory = workspace();
    let name = "Hero\u{1b}[2J\u{7f}\u{9b}31m星";
    let json = Project::new(name).expect("a project").to_json().expect("save");
    fs::write(directory.path().join(PROJECT), json).expect("write");
    let valid = run(directory.path(), &["validate", PROJECT]);
    let absent = "no\u{1b}]0;title\u{7}\u{9c}";
    let refused = run(directory.path(), &["validate", absent]);
    for text in [&valid.stdout, &refused.stdout, &refused.stderr] {
        let text = str::from_utf8(text).expect("UTF-8").trim_end_matches('\n');
        assert!(!text.chars().any(char::is_control), "{text:?}");
    }
    assert_eq!(success(&valid)["name"], name, "the JSON still means the same name");
    assert!(result(&refused)["message"].as_str().expect("a message").starts_with(absent), "the JSON still means the same path");
}

#[test]
fn req_015_a_closed_reader_ends_the_command_without_a_panic() {
    let directory = workspace();
    fs::write(directory.path().join("patch.json"), patch(&[FILL])).expect("write");
    for arguments in [&["validate", PROJECT][..], &["validate", "absent"], &["apply", PROJECT, "--patch", "patch.json", "--output", "out"]] {
        let output = command(directory.path(), arguments).stdout(without_reader()).output().expect("run");
        let reason = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {reason}");
        assert!(reason.starts_with("error: ") && !reason.contains("panicked"), "{reason}");
        let both = command(directory.path(), arguments).stdout(without_reader()).stderr(without_reader()).status().expect("run");
        assert_eq!(both.code(), Some(1), "{arguments:?} without any reader");
    }
}

#[cfg(unix)]
#[test]
fn req_015_a_write_that_fails_halfway_keeps_the_old_file_and_no_temporary_file() {
    let directory = workspace();
    let old = project(64, 64).to_json().expect("save");
    fs::write(directory.path().join(PROJECT), &old).expect("write");
    fs::write(directory.path().join("patch.json"), patch(&[FILL])).expect("write");
    for (output, names_after) in [(PROJECT, [PROJECT, "patch.json"]), ("new", [PROJECT, "patch.json"])] {
        let limited = format!(r#"trap '' XFSZ; ulimit -f 2; exec "$0" apply {PROJECT} --patch patch.json --output {output} --force"#);
        let run = Command::new("sh").args(["-c", &limited, env!("CARGO_BIN_EXE_chiyogami")]).current_dir(directory.path()).output().expect("run");
        assert_eq!(failure(&run)["error"], "FileAccess", "the file system refuses the rest");
        assert_eq!(names(&directory), names_after, "nothing is left behind");
        assert_eq!(fs::read_to_string(directory.path().join(PROJECT)).expect("read"), old, "the old file is complete");
    }
}

#[cfg(unix)]
#[test]
fn req_018_and_021_a_last_file_that_cannot_be_completed_keeps_all_the_old_ones() {
    let (_, walk) = sheet_workspace();
    let frames = [3, 4, 5, 6].map(|number| format!(r#"{{"op":"add_frame","after":"frame-1","id":"00000000-0000-4000-8000-00000000000{number}"}}"#));
    let walk = apply_patch(walk, patch(&frames.each_ref().map(String::as_str))).expect("a valid patch");
    let town = apply_patch(
        project(2, 1),
        patch(&[
            r#"{"op":"set_tile_size","image":"image-1","tile_size":[1,1]}"#,
            r#"{"op":"add_map","name":"Village","width":20,"height":20,"tile_size":[1,1],"layer_id":"layer-3"}"#,
            r#"{"op":"set_tiles","layer":"layer-3","x":0,"y":0,"rows":[[2,1]]}"#,
        ]),
    );
    for (project, export, last, others) in [
        (walk.project(), "export-sheet --output walk.png", "walk.json", &["walk.png"][..]),
        (town.expect("a valid patch").project(), "export-map --output town.tmj", "town.tmj", &["town-tiles-1.png", "town.png"]),
    ] {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join(PROJECT), project.to_json().expect("save")).expect("write");
        for before in [&[][..], &[others, &[last]].concat()] {
            for name in before {
                fs::write(directory.path().join(name), format!("old {name}")).expect("write");
            }
            let listed = names(&directory);
            let limited = format!(r#"trap '' XFSZ; ulimit -f 1; exec "$0" {export} --force {PROJECT}"#);
            let run = Command::new("sh").args(["-c", &limited, env!("CARGO_BIN_EXE_chiyogami")]).current_dir(directory.path()).output().expect("run");
            let error = failure(&run);
            assert!(error["message"].as_str().expect("a message").starts_with(&format!("{last}: ")), "the PNGs alone were small enough: {error}");
            assert_eq!(names(&directory), listed, "no temporary file");
            for name in before {
                assert_eq!(fs::read_to_string(directory.path().join(name)).expect("read"), format!("old {name}"));
            }
        }
    }
}
