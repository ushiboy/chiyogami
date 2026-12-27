#![cfg(test)]

use editor_core::{
    CelPosition, ChangeSet, Command, Direction, Edit, Editor, EditorError, FrameEdit, Image, ImageId, LayerEdit, LayerId, NewImage, Project, RangeEdit, Rect,
    Rejection, Tool,
};
use serde::de::DeserializeOwned;

const COLORS: [[u8; 4]; 2] = [[0; 4], [255, 0, 0, 255]];
const LARGEST_JSON: usize = 16 * 1024 * 1024;
const WHOLE: Rect = Rect { x: 0, y: 0, width: 2, height: 1 };

fn id<T: DeserializeOwned>(number: usize) -> T {
    serde_json::from_str(&format!("\"00000000-0000-4000-8000-{number:012}\"")).expect("an ID")
}

fn image(name: &str) -> NewImage<'_> {
    NewImage { name, width: 2, height: 1, colors: &COLORS, id: None, layer: None, frame: None }
}

fn three_images() -> Editor {
    let mut editor = Editor::new(Project::new("Town", 2, 1, &COLORS).expect("a project"));
    editor.add_image(image("Tree")).expect("a second image");
    editor.add_image(image("House")).expect("a third image");
    editor
}

fn point(x: u32, color: u8) -> [Command; 1] {
    [Command::point((x, 0), color)]
}

fn draw(editor: &mut Editor, image: usize, x: u32) -> ChangeSet {
    editor.apply(image, Edit::Draw(CelPosition::FIRST, &point(x, 1))).expect("a point")
}

fn leave_an_undo_and_a_redo(editor: &mut Editor, image: usize) {
    draw(editor, image, 0);
    draw(editor, image, 1);
    editor.step(Direction::Undo).expect("leave a redo");
}

fn assert_refused(editor: &mut Editor, error: EditorError, edit: impl FnOnce(&mut Editor) -> Result<ChangeSet, Rejection>) {
    let before = editor.project().clone();
    let state = editor.change_set();
    let shown: Vec<_> = (0..before.images().len()).map(|image| editor.rgba(image, 0, WHOLE)).collect();
    assert_eq!(edit(editor).map_err(|rejection| rejection.error), Err(error), "the edit is refused");
    assert_eq!(editor.project(), &before, "the project stays");
    assert_eq!(editor.change_set(), state, "the revision and both history directions stay");
    assert_eq!((0..before.images().len()).map(|image| editor.rgba(image, 0, WHOLE)).collect::<Vec<_>>(), shown, "the preview stays");
}

fn names(editor: &Editor) -> Vec<String> {
    let json: serde_json::Value = serde_json::from_str(&editor.project().to_json().expect("save")).expect("JSON");
    json["images"].as_array().expect("images").iter().map(|image| image["name"].as_str().expect("a name").to_owned()).collect()
}

fn editor_with_json_room(room: usize) -> Editor {
    let mut editor = Editor::new(Project::new("Star", 1004, 928, &COLORS).expect("a large project"));
    for _ in 1..9 {
        editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove(None))).expect("nine layers of 931,712 pixels");
    }
    let mut filler = LARGEST_JSON - room - editor.project().to_json().expect("measure").len();
    for layer in 0..9 {
        let added = filler.min(280 * r"\u0000".len());
        let name = "\0".repeat(added / r"\u0000".len()) + &"x".repeat("Layer 1".len() + added % r"\u0000".len());
        editor.apply(0, Edit::Layer(layer, LayerEdit::Rename(&name))).expect("a longer name");
        filler -= added;
    }
    assert_eq!(editor.project().to_json().expect("save").len(), LARGEST_JSON - room, "only the wanted room is left");
    editor
}

#[test]
fn req_001_an_added_image_is_empty_and_leaves_the_others_as_they_were() {
    let mut editor = three_images();
    draw(&mut editor, 1, 0);
    let before = editor.project().clone();
    let added = NewImage { name: "Moon", width: 3, height: 2, colors: &[[9, 9, 9, 0]], id: Some(id(1)), layer: Some(id(2)), frame: Some(id(3)) };
    let change = editor.add_image(added).expect("a fourth image");
    assert_eq!((change.revision, change.can_undo, change.can_redo), (4, false, false), "one revision that is not an undo step");
    let [others @ .., moon] = editor.project().images() else { panic!("four images") };
    assert_eq!(others, before.images(), "the other images stay as they were, in their order");
    assert_eq!((moon.id(), moon.layers()[0].id, moon.frame_ids().next()), (id::<ImageId>(1), id::<LayerId>(2), Some(id(3))), "the given IDs");
    assert_eq!((moon.width(), moon.height(), moon.colors()), (3, 2, [[9, 9, 9, 0]].as_slice()), "its own size and palette");
    assert_eq!(moon.pixels(CelPosition::FIRST), Some([0; 6].as_slice()), "one empty layer in one frame");
    assert_eq!(names(&editor), ["Image 1", "Tree", "House", "Moon"]);
}

#[test]
fn req_027_an_image_that_breaks_the_rules_of_a_new_project_or_repeats_an_id_is_not_added() {
    let mut editor = three_images();
    leave_an_undo_and_a_redo(&mut editor, 1);
    let taken = editor.project().images()[1].clone();
    let long = "x".repeat(301);
    for (added, error) in [
        (NewImage { width: 0, ..image("Moon") }, EditorError::InvalidDimensions),
        (NewImage { height: 1025, ..image("Moon") }, EditorError::ResourceLimit),
        (NewImage { colors: &[], ..image("Moon") }, EditorError::InvalidPalette),
        (NewImage { colors: &[[1; 4]], ..image("Moon") }, EditorError::InvalidPalette),
        (NewImage { colors: &[[0; 4]; 257], ..image("Moon") }, EditorError::ResourceLimit),
        (image(" "), EditorError::InvalidLayerName),
        (image(&long), EditorError::NameTooLong),
        (NewImage { id: Some(taken.id()), ..image("Moon") }, EditorError::InvalidReference),
        (NewImage { layer: Some(taken.layers()[0].id), ..image("Moon") }, EditorError::InvalidReference),
        (NewImage { frame: taken.frame_ids().next(), ..image("Moon") }, EditorError::InvalidReference),
    ] {
        assert_refused(&mut editor, error, |editor| editor.add_image(added));
    }
    editor.add_image(image(&long[1..])).expect("a name of 300 bytes, and a palette of two colors");
}

#[test]
fn req_027_a_65th_image_and_one_that_cannot_be_saved_are_not_added() {
    let mut most = three_images();
    for _ in 3..64 {
        most.add_image(image("Tree")).expect("up to 64 images");
    }
    leave_an_undo_and_a_redo(&mut most, 63);
    assert_refused(&mut most, EditorError::ResourceLimit, |editor| editor.add_image(image("Tree")));

    let mut small = three_images();
    let before = small.project().to_json().expect("save").len();
    small.add_image(image("Moon")).expect("measure");
    let needed = small.project().to_json().expect("save").len() - before;
    let mut full = editor_with_json_room(needed - 1);
    assert_refused(&mut full, EditorError::ResourceLimit, |editor| editor.add_image(image("Moon")));
    let mut exact = editor_with_json_room(needed);
    exact.add_image(image("Moon")).expect("exactly 16 MiB is allowed");
    assert_eq!(exact.project().to_json().expect("save").len(), LARGEST_JSON, "the file is full");
}

fn moon() -> Image {
    let mut moon = Editor::new(Project::new("Moon", 2, 1, &[[0; 4], [9; 4]]).expect("a project"));
    draw(&mut moon, 0, 1);
    moon.apply(0, Edit::Layer(0, LayerEdit::AddAbove(None))).expect("a second layer");
    moon.apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: None, duplicate: true })).expect("a second frame");
    moon.project().images()[0].clone()
}

#[test]
fn req_024_a_drawn_image_is_added_whole_after_the_others_and_leaves_them_as_they_were() {
    let mut editor = three_images();
    leave_an_undo_and_a_redo(&mut editor, 1);
    let (before, revision) = (editor.project().clone(), editor.change_set().revision);
    let moon = moon();
    let change = editor.add_drawn_image(moon.clone()).expect("a fourth image");
    assert_eq!((change.revision, change.can_undo, change.can_redo), (revision + 1, false, false), "one revision that is not an undo step");
    let [others @ .., last] = editor.project().images() else { panic!("four images") };
    assert_eq!((others, last), (before.images(), &moon));
}

#[test]
fn req_024_a_drawn_image_is_refused_during_a_stroke_beyond_a_limit_or_with_an_id_of_the_project() {
    let mut editor = three_images();
    leave_an_undo_and_a_redo(&mut editor, 1);
    let own = editor.project().images()[1].clone();
    assert_refused(&mut editor, EditorError::InvalidReference, |editor| editor.add_drawn_image(own));
    editor.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("a stroke");
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.add_drawn_image(moon()));
    editor.cancel();
    for _ in 3..64 {
        editor.add_drawn_image(moon()).expect("up to 64 images");
    }
    leave_an_undo_and_a_redo(&mut editor, 63);
    assert_refused(&mut editor, EditorError::ResourceLimit, |editor| editor.add_drawn_image(moon()));
    let mut full = editor_with_json_room(100);
    assert_refused(&mut full, EditorError::ResourceLimit, |editor| editor.add_drawn_image(moon()));
}

#[test]
fn req_006_renaming_an_image_changes_its_name_alone_and_the_same_name_is_not_an_edit() {
    let mut editor = three_images();
    leave_an_undo_and_a_redo(&mut editor, 1);
    let state = editor.change_set();
    assert_eq!(editor.rename_image(1, "Tree"), Ok(state), "the same name keeps the revision and the history");
    let long = "x".repeat(300);
    assert_refused(&mut editor, EditorError::InvalidLayerName, |editor| editor.rename_image(1, "　"));
    assert_refused(&mut editor, EditorError::NameTooLong, |editor| editor.rename_image(1, &format!("{long}x")));
    let change = editor.rename_image(1, &long).expect("the longest name");
    assert_eq!((change.revision, change.can_undo, change.can_redo), (state.revision + 1, false, false), "one revision and no undo step");
    assert_eq!(names(&editor), ["Image 1", &long, "House"]);
    editor.rename_image(2, &long).expect("names may repeat");

    let mut full = editor_with_json_room(3);
    assert_refused(&mut full, EditorError::ResourceLimit, |editor| editor.rename_image(0, "Image 1xxxx"));
    full.rename_image(0, "Image 1xxx").expect("exactly 16 MiB is allowed");
}

#[test]
fn req_001_deleting_an_image_keeps_the_others_but_not_the_last_or_a_locked_one() {
    let mut editor = three_images();
    editor.apply(1, Edit::Layer(0, LayerEdit::Locked(true))).expect("lock");
    assert_refused(&mut editor, EditorError::LayerLocked, |editor| editor.delete_image(1));
    leave_an_undo_and_a_redo(&mut editor, 2);
    let before = editor.project().clone();
    let change = editor.delete_image(0).expect("another image is locked, not this one");
    assert_eq!((change.revision, change.can_undo, change.can_redo), (7, false, false), "one revision and no undo step");
    assert_eq!(editor.project().images(), &before.images()[1..], "the others stay in their order");
    editor.delete_image(1).expect("one is left");
    assert_refused(&mut editor, EditorError::LastImage, |editor| editor.delete_image(0));
    assert!(EditorError::LastImage.to_string().contains("add another image first"), "what to do next");
}

#[test]
fn req_032_whether_an_image_can_be_deleted_is_told_with_the_reason_of_the_deletion_and_changes_nothing() {
    let mut editor = three_images();
    editor.apply(1, Edit::Layer(0, LayerEdit::Locked(true))).expect("lock");
    leave_an_undo_and_a_redo(&mut editor, 2);
    let before = (editor.project().clone(), editor.change_set());
    let answers = [0, 1, 2].map(|index| editor.check_image_deletion(index));
    assert_eq!((editor.project().clone(), editor.change_set()), before, "asking edits nothing and keeps the history");
    assert_eq!(answers.each_ref().map(Result::is_ok), [true, false, true]);
    assert_eq!(answers[1].clone().err(), editor.delete_image(1).err());

    let mut only = Editor::new(Project::new("One", 1, 1, &[[0; 4]]).expect("one image"));
    let last = only.check_image_deletion(0).expect_err("the last image stays");
    assert_eq!((last.error, Some(last)), (EditorError::LastImage, only.delete_image(0).err()));

    editor.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("start a stroke");
    assert_eq!(editor.check_image_deletion(2).expect_err("a stroke is open").error, EditorError::PreviewActive);
}

#[test]
fn req_005_only_a_successful_change_to_another_image_or_the_list_clears_the_history() {
    let saved = |editor: &Editor| editor.project().to_json().expect("save");
    for change in [
        (|editor| editor.apply(2, Edit::Draw(CelPosition::FIRST, &point(0, 1)))) as fn(&mut Editor) -> Result<ChangeSet, EditorError>,
        |editor| editor.apply(2, Edit::AppendColor([1; 4])),
        |editor| editor.apply(2, Edit::Layer(0, LayerEdit::Visible(false))),
        |editor| editor.apply(2, Edit::Frame(0, FrameEdit::Duration(1))),
        |editor| {
            editor.begin(2, CelPosition::FIRST, Tool::Pencil, (0, 0), 1)?;
            Ok(editor.commit())
        },
    ] {
        let mut editor = three_images();
        leave_an_undo_and_a_redo(&mut editor, 1);
        let before = saved(&editor);
        let answer = change(&mut editor).expect("an edit to another image");
        assert_eq!((answer.can_undo, answer.can_redo), (true, false), "only the new edit can be taken back");
        editor.step(Direction::Undo).expect("the new edit");
        assert_eq!((saved(&editor), editor.step(Direction::Undo)), (before, Err(EditorError::HistoryEmpty)), "the older edits stay as they are");
    }

    let mut editor = three_images();
    leave_an_undo_and_a_redo(&mut editor, 1);
    let state = editor.change_set();
    assert_eq!(editor.apply(2, Edit::Draw(CelPosition::FIRST, &point(0, 0))), Ok(state), "a drawing that changes nothing");
    assert_eq!(editor.apply(2, Edit::Layer(0, LayerEdit::Rename("Layer 1"))), Ok(state), "the same layer name");
    assert_eq!(editor.apply(2, Edit::Range(0, RangeEdit::Delete)), Err(EditorError::InvalidReference), "a refused edit");
    editor.begin(2, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("a stroke on another image");
    editor.cancel();
    assert_eq!(editor.change_set(), state, "none of them clears the history");
    let edited = saved(&editor);
    editor.step(Direction::Redo).expect("the redo is still there");
    editor.step(Direction::Undo).expect("undo it again");
    assert_eq!(saved(&editor), edited, "the history still fits the project");
}

#[test]
fn req_005_undo_and_redo_change_only_the_image_edited_last_and_name_it() {
    let mut editor = three_images();
    let ids = [0, 1, 2].map(|image| editor.project().images()[image].id());
    let blank = editor.project().clone();
    draw(&mut editor, 1, 0);
    editor.apply(1, Edit::Layer(0, LayerEdit::AddAbove(None))).expect("a layer");
    let drawn = editor.project().clone();
    let undone = editor.step(Direction::Undo).expect("the layer");
    assert_eq!((undone.1, undone.2), (ids[1], None), "the image, and every frame of it");
    let undone = editor.step(Direction::Undo).expect("the point");
    assert_eq!((undone.1, undone.2), (ids[1], Some(0)), "the image and the frame");
    assert_eq!(editor.project(), &blank, "back to the start");
    for _ in 0..2 {
        assert_eq!(editor.step(Direction::Redo).expect("redo").1, ids[1]);
    }
    assert_eq!(editor.project(), &drawn, "both edits return, on the same image");
    editor.begin(2, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("a stroke");
    assert_eq!(editor.step(Direction::Undo).expect("cancel the stroke").1, ids[2], "the image of the stroke");
}

#[test]
fn req_005_a_layer_id_used_again_in_another_image_or_a_moved_image_cannot_be_reached_by_the_history() {
    let mut editor = three_images();
    let add = Edit::Layer(0, LayerEdit::AddAbove(Some(id(7))));
    editor.apply(1, add).expect("a layer");
    editor.step(Direction::Undo).expect("free its ID");
    editor.apply(2, add).expect("use the ID in another image");
    assert_eq!(editor.step(Direction::Undo).map(|(change, ..)| change.can_undo), Ok(false), "only the second addition");
    editor.step(Direction::Redo).expect("the second addition");
    assert_eq!(editor.step(Direction::Redo), Err(EditorError::HistoryEmpty), "the first one cannot return");
    Project::from_json(editor.project().to_json().expect("save")).expect("no ID is repeated");

    leave_an_undo_and_a_redo(&mut editor, 1);
    editor.delete_image(0).expect("move the others up");
    let before = editor.project().clone();
    assert_eq!(
        (editor.step(Direction::Undo), editor.step(Direction::Redo)),
        (Err(EditorError::HistoryEmpty), Err(EditorError::HistoryEmpty)),
        "nothing to step to"
    );
    assert_eq!(editor.project(), &before, "no other image is changed instead");
}

#[test]
fn req_009_a_preview_shows_on_its_own_image_and_holds_back_changes_to_the_list() {
    let mut editor = three_images();
    leave_an_undo_and_a_redo(&mut editor, 1);
    editor.begin(1, CelPosition::FIRST, Tool::Pencil, (1, 0), 1).expect("a stroke");
    let shown = [0, 1, 2].map(|image| editor.rgba(image, 0, WHOLE).expect("a composite"));
    assert_eq!(shown, [vec![0; 8], [COLORS[1], COLORS[1]].concat(), vec![0; 8]], "only the image under the pen shows the stroke");
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.add_image(image("Moon")));
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.rename_image(2, "Barn"));
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.delete_image(2));
}

#[test]
fn req_009_the_area_to_repaint_names_its_image() {
    let mut editor = three_images();
    let ids = [0, 1, 2].map(|image| editor.project().images()[image].id());
    let at = |x| Rect { x, y: 0, width: 1, height: 1 };
    assert_eq!(editor.take_dirty(), None, "adding an image repaints no other");
    draw(&mut editor, 1, 0);
    draw(&mut editor, 1, 1);
    assert_eq!(editor.take_dirty(), Some((ids[1], WHOLE)), "areas of one image are joined");
    editor.apply(1, Edit::Draw(CelPosition::FIRST, &point(0, 0))).expect("erase");
    draw(&mut editor, 2, 1);
    assert_eq!(editor.take_dirty(), Some((ids[2], at(1))), "an area of another image is not joined");
    editor.delete_image(0).expect("move the others up");
    editor.step(Direction::Undo).expect_err("no step is left");
    draw(&mut editor, 0, 0);
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &point(0, 0))).expect("erase");
    editor.delete_image(1).expect("another image");
    assert_eq!(editor.take_dirty(), Some((ids[1], at(0))), "the area belongs to the image, not to its position");

    let block = editor.project().images()[0].copy(CelPosition::FIRST, at(1)).expect("copy");
    editor.add_image(image("Moon")).expect("an image to move the preview to");
    editor.preview(0, CelPosition::FIRST, editor_core::Region::Paste((0, 0), &block)).expect("a floating copy");
    editor.preview(1, CelPosition::FIRST, editor_core::Region::Paste((1, 0), &block)).expect("another image instead");
    assert_eq!(editor.take_dirty(), Some((editor.project().images()[1].id(), at(1))), "the preview now shown");
}

#[test]
fn req_011_an_image_edited_here_goes_into_the_saved_project_without_taking_back_what_others_saved() {
    let mut here = three_images();
    let mut elsewhere = Editor::new(here.project().clone());
    draw(&mut elsewhere, 2, 1);
    elsewhere.rename_image(1, "Oak").expect("rename the image that is edited here");
    elsewhere.delete_image(0).expect("delete another");
    elsewhere.add_drawn_image(moon()).expect("add another");
    let mut saved = Project::from_json(elsewhere.project().to_json().expect("save")).expect("open");

    draw(&mut here, 1, 0);
    here.apply(1, Edit::AppendColor([7; 4])).expect("a color");
    here.apply(1, Edit::Layer(0, LayerEdit::AddAbove(None))).expect("a layer");
    here.apply(1, Edit::Frame(0, FrameEdit::AddAfter { id: None, duplicate: true })).expect("a frame");
    let mine = here.project().clone();
    let theirs = saved.clone();
    saved.take_contents(&mine, 1).expect("the image is still there");

    let [oak, others @ ..] = saved.images() else { panic!("three images") };
    assert_eq!((others, oak.name()), (&theirs.images()[1..], "Oak"), "what the others saved, and the name they gave");
    here.rename_image(1, "Oak").expect("compare the contents");
    assert_eq!(oak, &here.project().images()[1], "its layers, frames, palette and pixels are those edited here");
}

#[test]
fn req_011_an_image_does_not_go_into_another_project_a_full_one_or_one_that_lacks_it_or_uses_its_ids() {
    let here = three_images();
    let refused = |mut saved: Project, own: &Project, error, reason| {
        let before = saved.clone();
        let rejection = saved.take_contents(own, 1).expect_err(reason);
        assert_eq!((rejection.error, rejection.message.contains(reason), &saved), (error, true, &before), "{}", rejection.message);
    };
    refused(three_images().project().clone(), here.project(), EditorError::InvalidReference, "another project");
    let mut without = Editor::new(here.project().clone());
    without.delete_image(1).expect("delete it");
    refused(without.project().clone(), here.project(), EditorError::InvalidReference, "no longer has this image");

    let mut taken = Editor::new(here.project().clone());
    taken.apply(2, Edit::Layer(0, LayerEdit::AddAbove(Some(id(7))))).expect("use the ID in another image");
    let mut own = Editor::new(here.project().clone());
    own.apply(1, Edit::Layer(0, LayerEdit::AddAbove(Some(id(7))))).expect("use the same ID here");
    refused(taken.project().clone(), own.project(), EditorError::InvalidReference, "already has the ID");

    let mut small = three_images();
    let before = small.project().to_json().expect("save").len();
    small.add_image(image("Tree")).expect("measure");
    let mut full = editor_with_json_room(small.project().to_json().expect("save").len() - before + 100);
    full.add_image(image("Tree")).expect("100 bytes are left");
    let mut own = Editor::new(full.project().clone());
    full.rename_image(0, &"y".repeat(67)).expect("60 bytes more fit alone");
    own.apply(1, Edit::Layer(0, LayerEdit::Rename(&"z".repeat(67)))).expect("60 bytes more fit alone here too");
    refused(full.project().clone(), own.project(), EditorError::ResourceLimit, "other tabs");
}

#[test]
fn req_011_an_image_added_here_goes_after_the_saved_ones_with_all_it_holds() {
    let mut here = three_images();
    let mut elsewhere = Editor::new(here.project().clone());
    elsewhere.add_image(image("House")).expect("add another");
    here.add_drawn_image(moon()).expect("add one here");
    let mut saved = elsewhere.project().clone();
    saved.take_added(here.project(), 3).expect("both fit");
    assert_eq!(saved.images(), [elsewhere.project().images(), &here.project().images()[3..]].concat());
}

#[test]
fn req_011_an_image_added_here_does_not_go_into_another_project_or_past_a_limit() {
    let mut here = three_images();
    here.add_drawn_image(moon()).expect("add one here");
    let refused = |mut saved: Project, own: &Project, error, reason| {
        let before = saved.clone();
        let rejection = saved.take_added(own, own.images().len() - 1).expect_err(reason);
        assert_eq!((rejection.error, rejection.message.contains(reason), &saved), (error, true, &before), "{}", rejection.message);
    };
    refused(three_images().project().clone(), here.project(), EditorError::InvalidReference, "another project");

    let mut many = Editor::new(here.project().clone());
    many.delete_image(3).expect("the image added here is not saved there");
    while many.project().images().len() < 64 {
        many.add_image(image("More")).expect("up to the limit");
    }
    refused(many.project().clone(), here.project(), EditorError::ResourceLimit, "at most 64 images");

    let full = editor_with_json_room(100);
    let mut own = Editor::new(full.project().clone());
    own.apply(0, Edit::Layer(0, LayerEdit::Rename("Shorter"))).expect("make room here");
    own.add_image(image("Tree")).expect("it fits here");
    refused(full.project().clone(), own.project(), EditorError::ResourceLimit, "other tabs");
}
