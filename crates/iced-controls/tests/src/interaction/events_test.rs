use super::*;
use crate::input;
use crate::style::Style;
use crate::tests::TextInputState;

#[test]
fn changing_the_input_lock_keeps_the_existing_text_input_focus() {
    let view = |locked| {
        lock_input(
            locked,
            input::view(Style::default(), "名称", "", |input| {
                input.on_input(|_| ())
            }),
        )
    };
    let mut tree = Tree::new(view(false));
    tree.state.downcast_mut::<TextInputState>().focus();
    for locked in [true, false] {
        tree.diff(view(locked));
        assert!(tree.state.downcast_ref::<TextInputState>().is_focused());
    }
}
