#![cfg(test)]

#[path = "common/project.rs"]
mod project;

use editor_core::{CelPosition, ColorChange, Command, Direction, Edit, Editor, EditorError, FrameEdit, LayerEdit, NewFrame, Project};

const MIDDLE: Command = Command::point((1, 0), 1);
const LEFT: Command = Command::fill((0, 0), 2);

fn editor(width: u32, height: u32) -> Editor {
    Editor::new(project::project_with_image("Star", width, height, &[[0; 4], [255; 4], [128; 4]]))
}

#[test]
fn a_failed_batch_with_overlapping_writes_preserves_the_project_revision_undo_and_redo() {
    let mut editor = editor(3, 1);
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[MIDDLE])).expect("the first edit");
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[LEFT])).expect("the second edit");
    editor.step(Direction::Undo).expect("leave one edit on each side of the cursor");
    let before = editor.project().clone();
    let revision = editor.revision();
    let invalid = Command::point((3, 0), 1);
    let result = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[LEFT, Command::point((0, 0), 1), invalid, MIDDLE]));

    assert_eq!(result, Err(EditorError::OutsideImage), "the third command fails");
    assert_eq!(editor.project(), &before, "the overlapping pixel keeps its original value");
    assert_eq!(editor.revision(), revision, "the failed batch did not advance revision");
    editor.step(Direction::Redo).expect("the original redo remains");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [2, 1, 0], "redo restores the second edit");
    editor.step(Direction::Undo).expect("undo the second edit");
    editor.step(Direction::Undo).expect("the original undo remains");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 0, 0], "undo reaches the original image");
}

#[test]
fn editing_after_undo_discards_only_the_redo_branch() {
    let mut editor = editor(3, 1);
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[MIDDLE])).expect("first batch");
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[LEFT])).expect("second batch");
    editor.step(Direction::Undo).expect("undo the second batch");
    let branch = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((2, 0), 2)])).expect("start a new branch");

    assert_eq!(editor.step(Direction::Redo), Err(EditorError::HistoryEmpty), "the old branch is gone");
    assert_eq!(editor.revision(), branch.revision, "an unavailable redo leaves the revision alone");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 1, 2], "the new branch remains visible");
    editor.step(Direction::Undo).expect("undo the new branch");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 1, 0], "the common parent is preserved");
    editor.step(Direction::Undo).expect("undo the first batch");
    assert_eq!(editor.step(Direction::Undo), Err(EditorError::HistoryEmpty), "no more edits remain");
    assert_eq!(editor.revision(), branch.revision + 2, "an unavailable undo leaves the revision alone");
}

#[test]
fn batches_with_no_net_change_preserve_revision_and_redo() {
    let mut editor = editor(3, 1);
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[MIDDLE])).expect("an edit to redo");
    let (before, ..) = editor.step(Direction::Undo).expect("return to empty pixels");
    let erase = Command::point((1, 0), 0);
    for commands in [&[][..], &[erase], &[MIDDLE, erase]] {
        let change = editor.apply(0, Edit::Draw(CelPosition::FIRST, commands)).expect("a valid no-op");
        assert_eq!(change, before, "{commands:?} leaves the edit state unchanged");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 0, 0], "no pixels changed");
    }
    editor.step(Direction::Redo).expect("all no-ops kept redo");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 1, 0], "the original batch was redone");
}

#[test]
fn an_oversized_batch_is_rejected_before_any_command_is_processed() {
    let mut editor = editor(32, 32);
    let mut commands = vec![MIDDLE; 10_001];
    commands[0] = Command::point((32, 0), 1);
    assert_eq!(editor.apply(0, Edit::Draw(CelPosition::FIRST, &commands)), Err(EditorError::ResourceLimit), "count is checked before coordinates");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0; 32 * 32], "no pixels changed");
    assert_eq!(editor.revision(), 0, "no revision was consumed");
    assert_eq!(editor.step(Direction::Undo), Err(EditorError::HistoryEmpty), "nothing was recorded");
    let boundary = editor.apply(0, Edit::Draw(CelPosition::FIRST, &commands[1..])).expect("exactly 10,000 commands fit");
    assert_eq!(boundary.revision, 1, "the maximum batch is one edit");
}

#[test]
fn exceeding_the_batch_pixel_visit_budget_by_one_preserves_the_project_revision_and_redo() {
    let mut editor = editor(1024, 1024);
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[MIDDLE])).expect("an edit to redo");
    let (before, ..) = editor.step(Direction::Undo).expect("back to an empty image");
    let mut commands = vec![Command::fill((0, 0), 0); 8];
    assert_eq!(editor.apply(0, Edit::Draw(CelPosition::FIRST, &commands)), Ok(before), "eight full-image estimates fit even when the fills do nothing");
    commands.push(MIDDLE);
    assert_eq!(editor.apply(0, Edit::Draw(CelPosition::FIRST, &commands)), Err(EditorError::ResourceLimit), "the point exceeds 8,388,608 visits by one");
    assert_eq!(editor.revision(), before.revision, "the batch consumed no revision");
    assert!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer").iter().all(|&pixel| pixel == 0), "no command changed the image");
    assert_eq!(editor.step(Direction::Undo), Err(EditorError::HistoryEmpty), "the rejected batch created no history");
    editor.step(Direction::Redo).expect("the original redo remains available");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer")[1], 1, "redo restores the original point");
}

#[test]
fn batch_work_counts_inclusive_line_lengths_and_rectangle_outlines() {
    let mut editor = editor(1024, 1024);
    let mut commands = vec![Command::fill((0, 0), 0); 7];
    commands.extend([Command::line((2, 1023), (0, 0), 0); 1023]);
    commands.push(Command::rectangle((255, 257), (0, 0), 0));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &commands)).expect("1,023 lines and a 1,024-pixel outline use the remaining image area");
    commands.push(Command::rectangle((3, 1), (3, 1), 1));
    assert_eq!(editor.apply(0, Edit::Draw(CelPosition::FIRST, &commands)), Err(EditorError::ResourceLimit), "even a one-pixel rectangle exceeds the budget");
    assert_eq!(editor.revision(), 0, "the extra pixel was rejected");
}

#[test]
fn the_default_history_budget_retains_seven_of_eight_full_image_fills() {
    let mut editor = editor(1024, 1024);
    for color in [1, 2, 1, 2, 1, 2, 1, 2] {
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((0, 0), color)])).expect("a full fill");
    }
    for color in [1, 2, 1, 2, 1, 2, 1] {
        editor.step(Direction::Undo).expect("one of seven retained batches");
        assert!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer").iter().all(|&index| index == color), "undo restores every pixel");
    }
    assert_eq!(editor.step(Direction::Undo), Err(EditorError::HistoryEmpty), "the oldest full fill no longer fits");
}

#[test]
fn a_line_shaped_rectangle_uses_one_visit_per_pixel_at_the_batch_limit() {
    let mut editor = editor(1024, 1024);
    let mut commands = vec![Command::fill((0, 0), 0); 7];
    commands.extend([Command::line((0, 0), (1023, 0), 0); 1023]);
    commands.push(Command::rectangle((1023, 1), (0, 1), 1));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &commands)).expect("the final 1024 visits fit exactly");
    commands.push(MIDDLE);
    assert_eq!(editor.apply(0, Edit::Draw(CelPosition::FIRST, &commands)), Err(EditorError::ResourceLimit), "one more visit exceeds the budget");
}

#[test]
fn undo_and_redo_restore_every_pixel_changed_by_a_batch() {
    let mut editor = editor(3, 1);
    let before = editor.project().clone();
    let applied = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[MIDDLE, LEFT, Command::point((1, 0), 2)])).expect("an ordered batch");
    assert_eq!(
        editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"),
        [2, 2, 0],
        "the middle point blocked the fill before being overwritten"
    );
    assert_eq!(applied.revision, 1, "one revision for the whole batch");
    let after = editor.project().clone();

    let (undone, ..) = editor.step(Direction::Undo).expect("undo the whole batch");
    assert_eq!(editor.project(), &before, "all original pixels are restored");
    assert_eq!(undone.revision, 2, "undo increments the revision once");

    let (redone, ..) = editor.step(Direction::Redo).expect("redo the whole batch");
    assert_eq!(editor.project(), &after, "all final pixels are restored");
    assert_eq!(redone.revision, 3, "redo increments the revision once");
}

#[test]
fn req_010_inserts_a_transparent_layer_above_the_selected_layer() {
    let mut e = editor(3, 1);
    e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("second layer");
    e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("insert between");
    assert_eq!(e.project().images()[0].layers().iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Layer 1", "Layer 3", "Layer 2"], "bottom to top");
    assert_eq!(e.project().images()[0].pixels(CelPosition { frame: 0, layer: 1 }), Some([0; 3].as_slice()), "the entire new cel is transparent");
    assert_eq!(e.revision(), 2, "one revision per layer");
}

#[test]
fn req_010_a_new_layer_never_takes_the_default_name_of_another_one() {
    let mut e = editor(1, 1);
    let names = |e: &Editor| e.project().images()[0].layers().iter().map(|layer| layer.name.clone()).collect::<Vec<_>>();
    for _ in 0..2 {
        e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add");
    }
    e.apply(0, Edit::Layer(0, LayerEdit::Delete)).expect("delete the first layer");
    e.apply(0, Edit::Layer(1, LayerEdit::AddAbove { id: None, name: None })).expect("add on top");
    assert_eq!(names(&e), ["Layer 3", "Layer 2", "Layer 4"], "three layers, but Layer 3 is there already");
    e.apply(0, Edit::Layer(2, LayerEdit::Delete)).expect("delete the top layer");
    e.apply(0, Edit::Layer(1, LayerEdit::AddAbove { id: None, name: None })).expect("add on top");
    assert_eq!(names(&e), ["Layer 3", "Layer 2", "Layer 4"], "a name that is free again");
    e.apply(0, Edit::Layer(1, LayerEdit::Delete)).expect("delete the middle layer");
    e.apply(0, Edit::Layer(1, LayerEdit::AddAbove { id: None, name: None })).expect("add on top");
    assert_eq!(names(&e), ["Layer 3", "Layer 4", "Layer 5"], "Layer 3 and Layer 4 are both there");
}

#[test]
fn req_005_restores_deleted_pixels_and_layer_order_with_one_undo() {
    let mut e = editor(3, 1);
    e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add");
    e.apply(0, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[MIDDLE])).expect("draw on upper layer");
    let before = e.project().clone();
    e.apply(0, Edit::Layer(1, LayerEdit::Delete)).expect("delete");
    let deleted = e.project().clone();
    assert_eq!(deleted.images()[0].layers().len(), 1, "one layer left");
    e.step(Direction::Undo).expect("restore");
    assert_eq!(e.project(), &before, "order and pixels restored");
    e.step(Direction::Redo).expect("delete again");
    assert_eq!(e.project(), &deleted, "redo removes the same layer");
    e.step(Direction::Undo).expect("restore again");
    e.step(Direction::Undo).expect("undo drawing");
    assert_eq!(e.project().images()[0].pixels(CelPosition { frame: 0, layer: 1 }), Some([0; 3].as_slice()), "the correct cel is cleared");
    e.step(Direction::Undo).expect("undo addition");
    e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("branch");
    assert_ne!(e.project().images()[0].layers()[1].id, before.images()[0].layers()[1].id, "each added layer has an ID of its own");
    e.apply(0, Edit::Layer(1, LayerEdit::Delete)).expect("delete on branch");
    let next = e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add after delete");
    assert_eq!(e.project().images()[0].layers()[1].name, "Layer 2", "the name counts the layers there are");
    assert_eq!(next.revision, 11, "every operation advances");
}

#[test]
fn req_005_undo_restores_layer_order_after_moving_a_painted_cel() {
    let mut e = editor(3, 1);
    e.apply(0, Edit::Draw(CelPosition::FIRST, &[MIDDLE])).expect("draw");
    for _ in 0..2 {
        e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("insert");
    }
    let before = e.project().clone();
    e.apply(0, Edit::Layer(0, LayerEdit::Reorder(2))).expect("move to top");
    assert_eq!(e.project().images()[0].pixels(CelPosition { frame: 0, layer: 2 }), Some([0, 1, 0].as_slice()), "pixels follow their layer");
    assert_eq!(e.project().images()[0].layers()[0].id, before.images()[0].layers()[1].id, "other layers keep their order");
    let moved = e.project().clone();
    e.step(Direction::Undo).expect("restore");
    assert_eq!(e.project(), &before, "initial order");
    e.step(Direction::Redo).expect("move again");
    assert_eq!(e.project(), &moved, "moved order");
}

#[test]
fn req_005_rename_accepts_duplicate_names_and_undo_restores_the_old_name() {
    let mut e = editor(1, 1);
    e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add");
    let change = e.apply(0, Edit::Layer(1, LayerEdit::Rename("Layer 1"))).expect("duplicate name");
    assert_eq!(change.revision, 2, "rename advances");
    assert_eq!(e.project().images()[0].layers()[1].name, "Layer 1", "duplicates allowed");
    assert_eq!(e.apply(0, Edit::Layer(1, LayerEdit::Rename("Layer 1"))), Ok(change), "same name is a no-op");
    e.step(Direction::Undo).expect("undo");
    assert_eq!(e.project().images()[0].layers()[1].name, "Layer 2", "original name");
    e.step(Direction::Redo).expect("redo");
    assert_eq!(e.project().images()[0].layers()[1].name, "Layer 1", "new name");
}

#[test]
fn req_005_consecutive_toggles_of_the_same_layer_attribute_cancel_only_their_history() {
    for (toggle, initial) in [(LayerEdit::Visible as fn(bool) -> LayerEdit<'static>, true), (LayerEdit::Locked, false)] {
        let mut e = editor(3, 1);
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[MIDDLE])).expect("prior edit");
        let before = e.project().clone();
        for value in [false, true] {
            e.apply(0, Edit::Layer(0, toggle(value == initial))).expect("toggle");
            assert_eq!(e.project() == &before, value, "the flag changes each time");
        }
        assert_eq!(e.revision(), 3, "both changes advance");
        e.step(Direction::Undo).expect("undo drawing");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST), Some([0; 3].as_slice()), "no empty toggle remains");
        assert_eq!(e.step(Direction::Undo), Err(EditorError::HistoryEmpty), "only the drawing was recorded");
        e.step(Direction::Redo).expect("draw again");
        e.apply(0, Edit::Layer(0, toggle(!initial))).expect("toggle");
        e.step(Direction::Undo).expect("leave the toggle in redo");
        let repeated = e.apply(0, Edit::Layer(0, toggle(!initial))).expect("the same toggle again");
        assert!(!repeated.can_redo, "it replaces redo instead of merging with it");
        e.step(Direction::Undo).expect("undo the new toggle");
        assert_eq!(e.project(), &before, "the flag is back");
        e.step(Direction::Undo).expect("undo drawing");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST), Some([0; 3].as_slice()), "the drawing is still a separate step");
    }
}

#[test]
fn req_005_toggles_do_not_merge_across_layers_attributes_or_a_redo_branch() {
    let mut e = editor(1, 1);
    e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add");
    for (i, op) in [(0, LayerEdit::Visible(false)), (1, LayerEdit::Visible(false)), (1, LayerEdit::Locked(true))] {
        e.apply(0, Edit::Layer(i, op)).expect("toggle");
    }
    e.step(Direction::Undo).expect("undo lock");
    assert!(!e.project().images()[0].layers()[1].locked && !e.project().images()[0].layers()[1].visible, "lock and visibility are independent");
    e.apply(0, Edit::Layer(1, LayerEdit::Visible(true))).expect("replace redo");
    assert_eq!(e.step(Direction::Redo), Err(EditorError::HistoryEmpty), "branch discarded");
    e.step(Direction::Undo).expect("undo showing");
    assert!(!e.project().images()[0].layers()[1].visible, "the prior hide was not merged");
    e.step(Direction::Undo).expect("undo hiding upper");
    assert!(!e.project().images()[0].layers()[0].visible && e.project().images()[0].layers()[1].visible, "different layers are independent");
    e.step(Direction::Undo).expect("undo hiding lower");
    assert!(e.project().images()[0].layers()[0].visible, "both shown");
}

#[test]
fn req_031_changes_every_layer_using_the_edited_palette_entry() {
    let mut editor = editor(3, 1);
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("second layer");
    for index in 0..2 {
        editor.apply(0, Edit::Draw(CelPosition { frame: 0, layer: index }, &[MIDDLE])).expect("use color one");
    }
    editor.apply(0, Edit::Layer(0, LayerEdit::Locked(true))).expect("lock lower layer");
    editor.apply(0, Edit::Layer(1, LayerEdit::Visible(false))).expect("hide upper layer");
    let before = editor.project().clone();
    let color = [17, 34, 51, 128];
    let change = editor.apply(0, Edit::SetColor(1, color)).expect("edit the shared palette");
    assert_eq!(change.revision, 6, "one revision for the whole palette edit");
    for index in 0..2 {
        let pixels = editor.project().images()[0].pixels(CelPosition { frame: 0, layer: index }).expect("layer");
        assert_eq!(pixels, [0, 1, 0], "indices stay fixed");
        assert_eq!(editor.project().images()[0].colors()[usize::from(pixels[1])], color, "the new RGBA applies on both layers");
    }
    let edited = editor.project().clone();
    editor.step(Direction::Undo).expect("undo the color change");
    assert_eq!(editor.project(), &before, "the original color is restored");
    editor.step(Direction::Redo).expect("redo the color change");
    assert_eq!(editor.project(), &edited, "the updated color is restored");
}

#[test]
fn req_031_reapplying_the_same_color_preserves_revision_and_redo() {
    let mut editor = editor(3, 1);
    editor.apply(0, Edit::SetColor(1, [8; 4])).expect("first change");
    editor.apply(0, Edit::SetColor(1, [9; 4])).expect("next change");
    let (before, ..) = editor.step(Direction::Undo).expect("undo");
    assert_eq!(editor.apply(0, Edit::SetColor(1, [8; 4])), Ok(before), "same color is a no-op");
    editor.step(Direction::Redo).expect("redo remains");
    assert_eq!(editor.project().images()[0].colors()[1], [9; 4], "redo restores the next color");
    editor.step(Direction::Undo).expect("undo next change");
    editor.step(Direction::Undo).expect("undo first change");
    assert_eq!(editor.project().images()[0].colors()[1], [255; 4], "original color");
}

#[test]
fn req_031_undo_and_redo_keep_added_colors_available_while_pixels_reference_them() {
    let mut editor = Editor::new(project::project_with_image("Star", 1, 1, &[[0; 4]; 255]));
    let initial = editor.project().clone();
    let color = [5, 9, 13, 127];
    let change = editor.apply(0, Edit::AppendColor(color)).expect("append the last color");
    assert_eq!(change.revision, 1, "one revision for the added entry");
    assert_eq!(editor.project().images()[0].colors().len(), 256, "the palette is full");
    assert_eq!(editor.project().images()[0].colors()[255], color, "added at the end");
    let added = editor.project().clone();
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 255)])).expect("use the new color");
    let painted = editor.project().clone();
    let (step, ..) = editor.step(Direction::Undo).expect("remove paint");
    assert_eq!(step.revision, 3, "undo advances");
    assert_eq!(editor.project(), &added, "the color remains after undoing the drawing");
    editor.step(Direction::Undo).expect("remove color");
    assert_eq!(editor.project(), &initial, "the original palette is restored");
    editor.step(Direction::Redo).expect("add color");
    assert_eq!(editor.project(), &added, "color is restored before the drawing");
    editor.step(Direction::Redo).expect("draw");
    assert_eq!(editor.project(), &painted, "both edits restored");
    assert_eq!(Project::from_json(editor.project().to_json().expect("save")), Ok(painted), "the index survives a round trip");
}

#[test]
fn req_031_deleting_an_unused_color_renumbers_every_cel_and_steps_with_the_drawing_before_it() {
    let palette = [[0; 4], [10, 0, 0, 255], [20, 0, 0, 255], [30, 0, 0, 255], [40, 0, 0, 128]];
    let mut editor = Editor::new(project::project_with_image("Star", 5, 1, &palette));
    let cels = [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(frame, layer)| CelPosition { frame, layer });
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("second layer");
    editor.apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty })).expect("second frame");
    for cel in cels {
        editor.apply(0, Edit::Draw(cel, &[0, 1, 3, 4].map(|color| Command::point((color, 0), color as u8)))).expect("every color but one");
    }
    editor.apply(0, Edit::Layer(0, LayerEdit::Locked(true))).expect("lock the lower layer");
    editor.apply(0, Edit::Layer(1, LayerEdit::Visible(false))).expect("hide the upper layer");
    let shown = |editor: &Editor| {
        let image = &editor.project().images()[0];
        cels.map(|cel| image.pixels(cel).expect("a cel").iter().map(|&pixel| image.colors()[usize::from(pixel)]).collect::<Vec<_>>())
    };
    let (before, colors) = (editor.project().clone(), shown(&editor));

    let change = editor.apply(0, Edit::DeleteColor(2)).expect("a locked or hidden layer does not matter");

    assert_eq!((change.revision, change.added, change.color_change), (9, None, Some(ColorChange::Removed(2))), "one step");
    let image = &editor.project().images()[0];
    assert_eq!(image.colors(), [palette[0], palette[1], palette[3], palette[4]], "the later colors move up");
    assert_eq!(cels.map(|cel| image.pixels(cel).expect("a cel")), [[0, 1, 0, 2, 3]; 4], "their numbers follow in every frame and layer");
    assert_eq!(shown(&editor), colors, "every pixel keeps its color");
    assert_eq!(Project::from_json(editor.project().to_json().expect("save")).as_ref(), Ok(editor.project()), "the result can be saved");
    let deleted = editor.project().clone();
    let (undone, ..) = editor.step(Direction::Undo).expect("undo the deletion");
    assert_eq!(undone.color_change, Some(ColorChange::Added(2)), "the color comes back at its number");
    assert_eq!(editor.project(), &before, "color and numbers return");
    for _ in 0..8 {
        editor.step(Direction::Undo).expect("undo the drawing recorded with the old numbers");
    }
    assert!(!editor.change_set().can_undo, "back at the start");
    for _ in 0..9 {
        editor.step(Direction::Redo).expect("redo everything");
    }
    assert_eq!(editor.project(), &deleted, "the same result again");
}

#[test]
fn req_031_deleting_every_unused_color_can_leave_only_the_transparent_one() {
    let mut editor = editor(1, 1);
    for _ in 0..2 {
        editor.apply(0, Edit::DeleteColor(1)).expect("an unused color");
    }
    assert_eq!(editor.project().images()[0].colors(), [[0; 4]], "the transparent color stays");
    editor.step(Direction::Undo).expect("undo");
    assert_eq!(editor.project().images()[0].colors(), [[0; 4], [128; 4]], "the last one deleted returns");
    let change = editor.apply(0, Edit::AppendColor([9; 4])).expect("a color at the end");
    assert_eq!(change.color_change, Some(ColorChange::Added(2)), "the last number tells of a change as well");
}
