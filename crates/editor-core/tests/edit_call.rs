#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/patch.rs"]
mod patching;
#[path = "common/project.rs"]
mod project;

use editor_core::{CelPosition, ColorChange, Direction, EditCall, EditScope, Edited, Editor, EditorError, Operation, Patch, Rect, Rejection, Target, Tool};
use ids::{known_ids, known_project};
use patching::apply_patch;
use serde_json::{Value, json};

const CLEAR: [u8; 4] = [0; 4];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const TOWN: &str = r##"{"operations":[
    {"op":"set_tile_size","image":"image-1","tile_size":[1,1]},
    {"op":"add_image","name":"Hero","width":2,"height":1,"palette":["#00000000","#112233FF"],"id":"image-2","layer_id":"layer-2","frame_id":"frame-2"},
    {"op":"add_map","name":"Village","width":2,"height":1,"tile_size":[1,1],"id":"map-1","layer_id":"layer-3"}
]}"##;
const POINT: &str = r#"{"layer":"layer-1","x":0,"y":0,"rows":["01"]}"#;
const TILE_COPY: &str = r#"{"layer":"layer-3","x":0,"y":0,"width":1,"height":1,"to":[1,0]}"#;
const CONTENTS: [(&str, &str, Target); 18] = [
    ("set_pixels", POINT, STAR),
    ("draw_line", r#"{"layer":"layer-1","from":[0,0],"to":[1,0],"color":2}"#, STAR),
    ("draw_rectangle", r#"{"layer":"layer-1","from":[0,0],"to":[1,0],"color":1}"#, STAR),
    ("flood_fill", r#"{"layer":"layer-1","at":[0,0],"color":2}"#, STAR),
    ("copy_region", r#"{"layer":"layer-1","x":0,"y":0,"width":1,"height":1,"to":[1,0]}"#, STAR),
    ("add_frame", r#"{"after":"frame-1","id":"frame-3"}"#, STAR),
    ("update_frame", r#"{"frame":"frame-3","change":{"duration_ms":80}}"#, STAR),
    ("set_range", r#"{"name":"walk","from":"frame-1","to":"frame-3"}"#, STAR),
    ("delete_range", r#"{"image":"image-1","name":"walk"}"#, STAR),
    ("delete_frame", r#"{"frame":"frame-3"}"#, STAR),
    ("add_color", r##"{"image":"image-1","rgba":"#445566FF"}"##, STAR),
    ("set_color", r##"{"image":"image-1","index":3,"rgba":"#778899FF"}"##, STAR),
    ("delete_color", r#"{"image":"image-1","index":3}"#, STAR),
    ("set_tiles", r#"{"layer":"layer-3","x":0,"y":0,"rows":[[1,2]]}"#, VILLAGE),
    ("copy_region", TILE_COPY, VILLAGE),
    ("add_layer", r#"{"above":"layer-3","id":"layer-4"}"#, VILLAGE),
    ("update_layer", r#"{"layer":"layer-4","change":{"visible":false}}"#, VILLAGE),
    ("delete_layer", r#"{"layer":"layer-4"}"#, VILLAGE),
];
const LIST: [(&str, &str); 6] = [
    ("rename_project", r#"{"name":"City"}"#),
    ("add_image", r##"{"name":"Tree","width":1,"height":1,"palette":["#00000000"]}"##),
    ("rename_image", r#"{"image":"image-1","name":"Sun"}"#),
    ("set_tile_size", r#"{"image":"image-2","tile_size":[1,1]}"#),
    ("add_map", r#"{"name":"Forest","width":1,"height":1,"tile_size":[1,1]}"#),
    ("rename_map", r#"{"map":"map-1","name":"Port"}"#),
];
const DELETIONS: [(&str, &str); 2] = [("delete_map", r#"{"map":"map-1"}"#), ("delete_image", r#"{"image":"image-2"}"#)];
const STAR: Target = Target::Image(0);
const HERO: Target = Target::Image(1);
const VILLAGE: Target = Target::Map(0);
const STAR_AREA: Rect = Rect { x: 0, y: 0, width: 2, height: 1 };

fn town() -> Editor {
    let project = known_project(&project::project_with_image("Star", 2, 1, &[CLEAR, RED, BLUE]));
    Editor::new(apply_patch(project, known_ids(TOWN)).expect("a town").project().clone())
}

fn showing(editor: &Editor, target: Target) -> EditScope {
    EditScope::Item(target.id(editor.project()))
}

fn call(editor: &mut Editor, scope: EditScope, tool: &str, arguments: &str) -> Result<Edited, Rejection> {
    let arguments = serde_json::from_str(&known_ids(arguments)).expect("a JSON object");
    editor.apply_call(EditCall::parse(tool, arguments)?, scope)
}

fn together(operations: &[(&str, &str)]) -> String {
    let named = operations.iter().map(|(tool, arguments)| {
        let mut operation: Value = serde_json::from_str(arguments).expect("a JSON object");
        operation["op"] = json!(tool);
        operation
    });
    json!({"operations": named.collect::<Vec<_>>()}).to_string()
}

fn refused(editor: &mut Editor, scope: EditScope, tool: &str, arguments: &str) -> Rejection {
    let before = (editor.project().clone(), editor.change_set());
    let Err(rejection) = call(editor, scope, tool, arguments) else { panic!("{tool} is refused in {scope:?}") };
    assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1), "{tool} changes nothing");
    rejection
}

fn assert_not_open(rejection: &Rejection, advice: &str) {
    assert_eq!(rejection.error, EditorError::NotOpenInPage, "{rejection:?}");
    assert!(rejection.message.contains(&known_ids(advice)), "{rejection:?} says {advice}");
}

#[test]
fn req_028_no_call_touches_a_stroke_in_progress_while_the_undo_of_the_user_still_cancels_it() {
    let mut editor = town();
    let scope = showing(&editor, STAR);
    for color in ["01", "02", "01"] {
        call(&mut editor, scope, "set_pixels", &POINT.replace("01", color)).expect("a point");
    }
    editor.step(Direction::Undo).expect("something to redo");
    editor.take_dirty();
    let committed = editor.project().clone();
    let batch = together(&[("set_pixels", POINT)]);
    for (tool, arguments) in
        [("undo", "{}"), ("undo", r#"{"steps":2}"#), ("redo", "{}"), ("set_pixels", POINT), ("copy_region", TILE_COPY), ("apply_operations", &batch)]
    {
        editor.begin(0, CelPosition::FIRST, Tool::Pencil, (1, 0), 1).expect("a stroke");
        let rejection = refused(&mut editor, scope, tool, arguments);
        assert_eq!(rejection.error, EditorError::PreviewActive, "{tool}");
        assert!(rejection.message.contains("wait") && rejection.message.contains("get_project"), "{rejection:?}");
        assert_eq!(editor.rgba(0, 0, STAR_AREA).expect("the picture")[4..], RED, "the stroke is still shown after {tool}");
        editor.step(Direction::Undo).expect("the user cancels the stroke");
        assert_eq!(editor.project(), &committed, "only the stroke is gone");
    }
    editor.step(Direction::Redo).expect("the step to redo is still there");
}

#[test]
fn req_014_an_edit_page_takes_only_edits_of_the_contents_of_what_it_shows() {
    let mut editor = town();
    for (tool, arguments, target) in CONTENTS {
        for other in [STAR, HERO, VILLAGE].into_iter().filter(|&shown| shown != target) {
            let scope = showing(&editor, other);
            let open = if target == STAR { "open the image image-1" } else { "open the map map-1" };
            assert_not_open(&refused(&mut editor, scope, tool, arguments), open);
        }
        assert_not_open(&refused(&mut editor, EditScope::List, tool, arguments), "open the");
        let scope = showing(&editor, target);
        call(&mut editor, scope, tool, arguments).unwrap_or_else(|rejection| panic!("{tool}: {rejection:?}"));
    }
}

#[test]
fn req_014_the_management_page_takes_only_changes_to_the_list() {
    let mut editor = town();
    for (tool, arguments) in LIST {
        for shown in [STAR, VILLAGE] {
            let scope = showing(&editor, shown);
            assert_not_open(&refused(&mut editor, scope, tool, arguments), "go back to the list of images and maps");
        }
        call(&mut editor, EditScope::List, tool, arguments).unwrap_or_else(|rejection| panic!("{tool}: {rejection:?}"));
    }
    assert_eq!(refused(&mut editor, EditScope::List, "undo", "{}").error, EditorError::HistoryEmpty, "the list has no steps");
}

#[test]
fn req_028_an_image_or_a_map_is_deleted_only_without_a_page() {
    let mut editor = town();
    for (tool, arguments) in DELETIONS {
        for scope in [EditScope::List, showing(&editor, HERO)] {
            assert_not_open(&refused(&mut editor, scope, tool, arguments), "ask the user to delete it there");
        }
        call(&mut editor, EditScope::Project, tool, arguments).unwrap_or_else(|rejection| panic!("{tool}: {rejection:?}"));
    }
}

#[test]
fn req_028_a_page_refuses_a_deletion_whatever_it_says_about_unsaved_changes() {
    let mut editor = town();
    for (tool, arguments) in DELETIONS {
        for scope in [EditScope::List, showing(&editor, HERO)] {
            let with = |discard: Value| {
                let mut arguments: Value = serde_json::from_str(arguments).expect("a JSON object");
                arguments["discard_changes"] = discard;
                arguments.to_string()
            };
            for discard in [false, true] {
                assert_not_open(&refused(&mut editor, scope, tool, &with(json!(discard))), "ask the user to delete it there");
            }
            assert_eq!(refused(&mut editor, scope, tool, &with(json!("yes"))).error, EditorError::InvalidInput, "{tool} takes true or false");
        }
    }
}

#[test]
fn req_028_no_other_way_into_the_core_deletes_what_a_page_keeps() {
    let mut editor = town();
    for (tool, arguments) in DELETIONS {
        let batch = known_ids(&together(&[("rename_project", LIST[0].1), (tool, arguments)]));
        let patch = Patch::from_json(batch).expect("a patch");
        let rejection = editor.clone().apply_patch(patch, EditScope::List).err().expect("a refused patch");
        assert_eq!(rejection.operation, Some(1), "{tool}");
        assert_not_open(&rejection, "ask the user to delete it there");
        let mut operation: Value = serde_json::from_str(&known_ids(arguments)).expect("a JSON object");
        operation["op"] = json!(tool);
        let operation: Operation = serde_json::from_value(operation).expect("an operation");
        let before = (editor.project().clone(), editor.change_set());
        let rejection = editor.apply_call(EditCall::Edit(operation), EditScope::List).err().expect("a refused call");
        assert_not_open(&rejection, "ask the user to delete it there");
        assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1), "{tool} changes nothing");
    }
}

#[test]
fn req_014_a_page_undoes_and_redoes_only_the_edits_of_what_it_shows() {
    let mut editor = town();
    for (tool, arguments, target, open) in [("set_pixels", POINT, STAR, "open the image image-1"), ("set_tiles", CONTENTS[13].1, VILLAGE, "open the map map-1")]
    {
        let own = showing(&editor, target);
        call(&mut editor, own, tool, arguments).expect("a step to undo");
        call(&mut editor, own, "add_layer", if target == STAR { r#"{"above":"layer-1"}"# } else { r#"{"above":"layer-3"}"# }).expect("a step to redo");
        call(&mut editor, own, "undo", "{}").expect("one step back");
        for step in ["undo", "redo"] {
            for scope in [STAR, HERO, VILLAGE].map(|shown| showing(&editor, shown)).into_iter().chain([EditScope::List]).filter(|&scope| scope != own) {
                assert_not_open(&refused(&mut editor, scope, step, r#"{"steps":2}"#), open);
            }
            call(&mut editor, own, step, "{}").expect("the page that shows it");
        }
    }
}

#[test]
fn req_028_one_operation_outside_the_page_refuses_the_whole_batch_and_gives_its_number() {
    let mut editor = town();
    let scope = showing(&editor, STAR);
    call(&mut editor, scope, "set_pixels", POINT).expect("a step to undo");
    for (tool, arguments) in [CONTENTS[13], CONTENTS[14]].map(|(tool, arguments, _)| (tool, arguments)).into_iter().chain(LIST) {
        let batch = together(&[("draw_line", CONTENTS[1].1), ("add_layer", r#"{"above":"layer-1","id":"layer-4"}"#), (tool, arguments)]);
        let rejection = refused(&mut editor, scope, "apply_operations", &batch);
        assert_eq!((rejection.error, rejection.operation), (EditorError::NotOpenInPage, Some(2)), "{tool}");
    }
    let own = together(&[("add_layer", r#"{"above":"layer-1","id":"layer-4"}"#), ("set_pixels", &POINT.replace("layer-1", "layer-4"))]);
    call(&mut editor, scope, "apply_operations", &own).expect("a layer added by the batch belongs to the image as well");
}

#[test]
fn req_031_a_call_tells_every_change_of_the_color_numbers_in_order() {
    let mut editor = town();
    let scope = showing(&editor, STAR);
    let batch = together(&[
        ("delete_color", r#"{"image":"image-1","index":1}"#),
        ("set_pixels", POINT),
        ("add_color", r##"{"image":"image-1","rgba":"#445566FF"}"##),
        ("add_color", r##"{"image":"image-1","rgba":"#778899FF"}"##),
        ("delete_color", r#"{"image":"image-1","index":2}"#),
    ]);
    let changes = |edited: Edited| edited.color_changes;
    let [first, last] = [ColorChange::Removed(1), ColorChange::Removed(2)];
    let added = [ColorChange::Added(2), ColorChange::Added(3)];
    let edited = call(&mut editor, scope, "apply_operations", &batch).expect("a batch");
    assert_eq!(changes(edited), [first, added[0], added[1], last]);
    let undone = call(&mut editor, scope, "undo", r#"{"steps":9}"#).expect("five steps");
    let answer = serde_json::to_value(&undone.answer).expect("JSON");
    assert_eq!((&answer["steps"], &answer["image_id"]), (&json!(5), &json!(known_ids("image-1"))));
    assert_eq!(changes(undone), [ColorChange::Added(2), ColorChange::Removed(3), ColorChange::Removed(2), ColorChange::Added(1)]);
    let redone = call(&mut editor, scope, "redo", r#"{"steps":3}"#).expect("three steps");
    assert_eq!(changes(redone), [first, added[0]], "only those of the steps made again");
}
