use super::*;
use crate::input;
use crate::style::Style;
use crate::tests::TextInputState;

fn list(keys: [u32; 3]) -> Element<'static, ()> {
    reorder_column(
        Style::default(),
        keys.map(|key| {
            (
                key,
                input::view(Style::default(), "名称", "", |input| {
                    input.on_input(|_| ())
                }),
            )
        }),
        0.0,
        ReorderDrag::Disabled,
    )
}

#[test]
fn child_focus_follows_its_key_and_is_dropped_when_the_key_disappears() {
    let mut tree = widget::Tree::new(list([1, 2, 3]));
    tree.children[1]
        .state
        .downcast_mut::<TextInputState>()
        .focus();
    tree.diff(list([2, 3, 1]));
    assert!(
        tree.children[0]
            .state
            .downcast_ref::<TextInputState>()
            .is_focused()
    );
    assert!(
        !tree.children[1]
            .state
            .downcast_ref::<TextInputState>()
            .is_focused()
    );
    tree.diff(list([4, 3, 1]));
    assert!(
        !tree.children[0]
            .state
            .downcast_ref::<TextInputState>()
            .is_focused()
    );
}
