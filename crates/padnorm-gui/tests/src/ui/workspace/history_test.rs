use super::History;

#[test]
fn dragging_is_one_step_and_new_edits_discard_redo() {
    let mut history = History::default();
    history.record(1, &2, Some(()));
    history.record(2, &3, Some(()));
    history.end_edit();
    history.record(3, &4, Some(()));
    assert_eq!(history.undo(4), Some(3));
    assert_eq!(history.undo(3), Some(1));
    assert!(!history.can_undo());
    assert_eq!(history.redo(1), Some(3));
    history.record(3, &3, None);
    assert!(history.can_redo());
    history.record(3, &6, None);
    assert!(!history.can_redo());
    history.clear();
    history.record(6, &7, Some(()));
    history.record(7, &6, Some(()));
    assert!(!history.can_undo());
}
