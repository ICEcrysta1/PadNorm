use super::*;

#[test]
fn group_order_sets_positions_in_selection_order() {
    let groups: Groups = serde_saphyr::from_str(
        "top: [back, start]\nleft: [left_trigger, left_shoulder]\nright: [right_trigger, right_shoulder]\nbottom: [guide, south]\n",
    )
    .unwrap();
    let selections = [
        "left_shoulder",
        "start",
        "right_trigger",
        "back",
        "guide",
        "left_trigger",
        "south",
        "right_shoulder",
    ]
    .map(|id| Selection::parse(id).unwrap());
    let positions = groups.positions(&selections, |_| true).unwrap();
    let [
        (Side::Left, left_shoulder),
        (Side::Top, start),
        (Side::Right, right_trigger),
        (Side::Top, back),
        (Side::Bottom, guide),
        (Side::Left, left_trigger),
        (Side::Bottom, south),
        (Side::Right, right_shoulder),
    ] = positions.as_slice()
    else {
        panic!("组内顺序决定排位，返回值应与输入的控件顺序对应：{positions:?}");
    };
    for (bounds, x, y) in [
        (left_shoulder, 16.0, 60.0),
        (start, 365.0, 0.0),
        (right_trigger, 664.0, 10.0),
        (back, 315.0, 0.0),
        (guide, 315.0, 404.0),
        (left_trigger, 16.0, 10.0),
        (south, 365.0, 404.0),
        (right_shoulder, 664.0, 60.0),
    ] {
        assert_eq!(
            *bounds,
            Rectangle {
                x,
                y,
                width: 40.0,
                height: 40.0,
            }
        );
    }
}

#[test]
fn touchpad_modes_use_the_same_top_button_pitch() {
    for (split, slots) in [
        (false, &["back", "touchpad_first_whole", "start"][..]),
        (
            true,
            &[
                "back",
                "touchpad_first_left",
                "touchpad_first_right",
                "start",
            ][..],
        ),
    ] {
        let groups: Groups = serde_saphyr::from_str(
            "top: [back, touchpad_first_whole, touchpad_first_left, touchpad_first_right, start]\nleft: []\nright: []\nbottom: []\n",
        )
        .unwrap();
        let selections: Vec<_> = slots
            .iter()
            .map(|id| Selection::parse(id).unwrap())
            .collect();
        let positions = groups
            .positions(&selections, |item| {
                item.is_active(padnorm_core::mapping::Touchpads {
                    first: split,
                    ..Default::default()
                })
            })
            .unwrap();
        assert_eq!(positions.len(), slots.len());
        assert!(
            positions
                .windows(2)
                .all(|pair| { pair[1].1.center_x() - pair[0].1.center_x() == BUTTON_PITCH })
        );
        assert_eq!(
            (positions[0].1.center_x() + positions[positions.len() - 1].1.center_x()) / 2.0,
            CANVAS.width / 2.0,
        );
    }
}

#[test]
fn groups_require_each_control_exactly_once() {
    let selections = ["back", "start"].map(|id| Selection::parse(id).unwrap());
    for (top, left) in [
        ("[back, start]", "[back]"),
        ("[back]", "[]"),
        ("[back, start, guide]", "[]"),
    ] {
        let groups: Groups = serde_saphyr::from_str(&format!(
            "top: {top}\nleft: {left}\nright: []\nbottom: []\n"
        ))
        .unwrap();
        assert!(
            groups.positions(&selections, |_| true).is_err(),
            "布局包含重复、缺失或型号未声明的控件：{top} {left}"
        );
    }
}
