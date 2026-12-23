#![cfg(test)]

use editor_core::{Command, Editor, EditorError, Project};

const MIDDLE: Command = Command::point((1, 0), 1);
const LEFT: Command = Command::fill((0, 0), 2);

fn editor(width: u32, height: u32) -> Editor {
    Editor::new(Project::new("Star", width, height, &[[0; 4], [255; 4], [128; 4]]).expect("a three-color project"))
}

#[test]
fn a_failed_batch_with_overlapping_writes_preserves_the_project_revision_undo_and_redo() {
    let mut editor = editor(3, 1);
    editor.apply(&[MIDDLE]).expect("the first edit");
    editor.apply(&[LEFT]).expect("the second edit");
    editor.undo().expect("leave one edit on each side of the cursor");
    let before = editor.project().clone();
    let revision = editor.revision();
    let invalid = Command::point((3, 0), 1);
    let result = editor.apply(&[LEFT, Command::point((0, 0), 1), invalid, MIDDLE]);

    assert_eq!(result, Err(EditorError::OutsideImage), "the third command fails");
    assert_eq!(editor.project(), &before, "the overlapping pixel keeps its original value");
    assert_eq!(editor.revision(), revision, "the failed batch did not advance revision");
    editor.redo().expect("the original redo remains");
    assert_eq!(editor.project().pixels(), [2, 1, 0], "redo restores the second edit");
    editor.undo().expect("undo the second edit");
    editor.undo().expect("the original undo remains");
    assert_eq!(editor.project().pixels(), [0, 0, 0], "undo reaches the original image");
}

#[test]
fn editing_after_undo_discards_only_the_redo_branch() {
    let mut editor = editor(3, 1);
    editor.apply(&[MIDDLE]).expect("first batch");
    editor.apply(&[LEFT]).expect("second batch");
    editor.undo().expect("undo the second batch");
    let branch = editor.apply(&[Command::point((2, 0), 2)]).expect("start a new branch");

    assert_eq!(editor.redo(), Err(EditorError::HistoryEmpty), "the old branch is gone");
    assert_eq!(editor.revision(), branch.revision, "an unavailable redo leaves the revision alone");
    assert_eq!(editor.project().pixels(), [0, 1, 2], "the new branch remains visible");
    editor.undo().expect("undo the new branch");
    assert_eq!(editor.project().pixels(), [0, 1, 0], "the common parent is preserved");
    editor.undo().expect("undo the first batch");
    assert_eq!(editor.undo(), Err(EditorError::HistoryEmpty), "no more edits remain");
    assert_eq!(editor.revision(), branch.revision + 2, "an unavailable undo leaves the revision alone");
}

#[test]
fn batches_with_no_net_change_preserve_revision_and_redo() {
    let mut editor = editor(3, 1);
    editor.apply(&[MIDDLE]).expect("an edit to redo");
    let before = editor.undo().expect("return to empty pixels");
    let erase = Command::point((1, 0), 0);
    for commands in [&[][..], &[erase], &[MIDDLE, erase]] {
        let change = editor.apply(commands).expect("a valid no-op");
        assert_eq!(change, before, "{commands:?} leaves the edit state unchanged");
        assert_eq!(editor.project().pixels(), [0, 0, 0], "no pixels changed");
    }
    editor.redo().expect("all no-ops kept redo");
    assert_eq!(editor.project().pixels(), [0, 1, 0], "the original batch was redone");
}

#[test]
fn an_oversized_batch_is_rejected_before_any_command_is_processed() {
    let mut editor = editor(32, 32);
    let mut commands = vec![MIDDLE; 10_001];
    commands[0] = Command::point((32, 0), 1);
    assert_eq!(editor.apply(&commands), Err(EditorError::ResourceLimit), "count is checked before coordinates");
    assert_eq!(editor.project().pixels(), [0; 32 * 32], "no pixels changed");
    assert_eq!(editor.revision(), 0, "no revision was consumed");
    assert_eq!(editor.undo(), Err(EditorError::HistoryEmpty), "nothing was recorded");
    let boundary = editor.apply(&commands[1..]).expect("exactly 10,000 commands fit");
    assert_eq!(boundary.revision, 1, "the maximum batch is one edit");
}

#[test]
fn exceeding_the_batch_pixel_visit_budget_by_one_preserves_the_project_revision_and_redo() {
    let mut editor = editor(1024, 1024);
    editor.apply(&[MIDDLE]).expect("an edit to redo");
    let before = editor.undo().expect("back to an empty image");
    let mut commands = vec![Command::fill((0, 0), 0); 8];
    assert_eq!(editor.apply(&commands), Ok(before), "eight full-image estimates fit even when the fills do nothing");
    commands.push(MIDDLE);
    assert_eq!(editor.apply(&commands), Err(EditorError::ResourceLimit), "the point exceeds 8,388,608 visits by one");
    assert_eq!(editor.revision(), before.revision, "the batch consumed no revision");
    assert!(editor.project().pixels().iter().all(|&pixel| pixel == 0), "no command changed the image");
    assert_eq!(editor.undo(), Err(EditorError::HistoryEmpty), "the rejected batch created no history");
    editor.redo().expect("the original redo remains available");
    assert_eq!(editor.project().pixels()[1], 1, "redo restores the original point");
}

#[test]
fn batch_work_counts_inclusive_line_lengths_and_rectangle_outlines() {
    let mut editor = editor(1024, 1024);
    let mut commands = vec![Command::fill((0, 0), 0); 7];
    commands.extend([Command::line((2, 1023), (0, 0), 0); 1023]);
    commands.push(Command::rectangle((255, 257), (0, 0), 0));
    editor.apply(&commands).expect("1,023 lines and a 1,024-pixel outline use the remaining image area");
    commands.push(Command::rectangle((3, 1), (3, 1), 1));
    assert_eq!(editor.apply(&commands), Err(EditorError::ResourceLimit), "even a one-pixel rectangle exceeds the budget");
    assert_eq!(editor.revision(), 0, "the extra pixel was rejected");
}

#[test]
fn the_default_history_budget_retains_seven_of_eight_full_image_fills() {
    let mut editor = editor(1024, 1024);
    for color in [1, 2, 1, 2, 1, 2, 1, 2] {
        editor.apply(&[Command::fill((0, 0), color)]).expect("a full fill");
    }
    for color in [1, 2, 1, 2, 1, 2, 1] {
        editor.undo().expect("one of seven retained batches");
        assert!(editor.project().pixels().iter().all(|&index| index == color), "undo restores every pixel");
    }
    assert_eq!(editor.undo(), Err(EditorError::HistoryEmpty), "the oldest full fill no longer fits");
}

#[test]
fn a_line_shaped_rectangle_uses_one_visit_per_pixel_at_the_batch_limit() {
    let mut editor = editor(1024, 1024);
    let mut commands = vec![Command::fill((0, 0), 0); 7];
    commands.extend([Command::line((0, 0), (1023, 0), 0); 1023]);
    commands.push(Command::rectangle((1023, 1), (0, 1), 1));
    editor.apply(&commands).expect("the final 1024 visits fit exactly");
    commands.push(MIDDLE);
    assert_eq!(editor.apply(&commands), Err(EditorError::ResourceLimit), "one more visit exceeds the budget");
}

#[test]
fn undo_and_redo_restore_every_pixel_changed_by_a_batch() {
    let mut editor = editor(3, 1);
    let before = editor.project().clone();
    let applied = editor.apply(&[MIDDLE, LEFT, Command::point((1, 0), 2)]).expect("an ordered batch");
    assert_eq!(editor.project().pixels(), [2, 2, 0], "the middle point blocked the fill before being overwritten");
    assert_eq!(applied.revision, 1, "one revision for the whole batch");
    let after = editor.project().clone();

    let undone = editor.undo().expect("undo the whole batch");
    assert_eq!(editor.project(), &before, "all original pixels are restored");
    assert_eq!(undone.revision, 2, "undo increments the revision once");

    let redone = editor.redo().expect("redo the whole batch");
    assert_eq!(editor.project(), &after, "all final pixels are restored");
    assert_eq!(redone.revision, 3, "redo increments the revision once");
}
