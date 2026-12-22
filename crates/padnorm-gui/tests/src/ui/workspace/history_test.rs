use super::History;

#[test]
fn dragging_is_one_step_and_new_edits_discard_redo() {
    let mut history = History::default();
    history.record(1, &2, Some(()));
    history.record(2, &3, Some(()));
    history.end_edit();
    history.record(3, &4, Some(()));
    let mut current = 4;
    assert!(history.undo(&mut current));
    assert_eq!(current, 3);
    assert!(history.undo(&mut current));
    assert_eq!(current, 1);
    assert!(!history.can_undo());
    assert!(history.redo(&mut current));
    assert_eq!(current, 3);
    history.record(3, &3, None);
    assert!(history.can_redo());
    history.record(3, &6, None);
    assert!(!history.can_redo());
    history.clear();
    history.record(6, &7, Some(()));
    history.record(7, &6, Some(()));
    assert!(!history.can_undo());
}
