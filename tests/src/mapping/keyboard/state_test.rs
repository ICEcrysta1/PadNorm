use super::*;

#[test]
fn keys_keep_independent_state_across_bitset_words() {
    let mut state = State::default();
    for &key in Key::ALL {
        assert!(!state.pressed(key));
        state.press(key);
    }
    for (index, &key) in Key::ALL.iter().enumerate() {
        assert!(state.pressed(key));
        state.set(key, false);
        assert!(Key::ALL[..=index].iter().all(|&key| !state.pressed(key)));
        assert!(Key::ALL[index + 1..].iter().all(|&key| state.pressed(key)));
    }
    assert_eq!(state, State::default());
}
