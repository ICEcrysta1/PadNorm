use super::*;

#[test]
fn group_order_sets_positions_in_selection_order() {
    let groups: Groups = serde_saphyr::from_str(
        "top: [select, start]\nleft: [left_trigger, left_shoulder]\nright: [right_trigger, right_shoulder]\nbottom: [home, south]\n",
    )
    .unwrap();
    let selections = [
        "left_shoulder",
        "start",
        "right_trigger",
        "select",
        "home",
        "left_trigger",
        "south",
        "right_shoulder",
    ]
    .map(|id| Selection::parse(id).unwrap());
    let positions = groups.positions(&selections).unwrap();
    let [
        (Side::Left, left_shoulder),
        (Side::Top, start),
        (Side::Right, right_trigger),
        (Side::Top, select),
        (Side::Bottom, home),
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
        (select, 315.0, 0.0),
        (home, 315.0, 404.0),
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
fn groups_require_each_control_exactly_once() {
    let selections = ["select", "start"].map(|id| Selection::parse(id).unwrap());
    for (top, left) in [
        ("[select, start]", "[select]"),
        ("[select]", "[]"),
        ("[select, start, home]", "[]"),
    ] {
        let groups: Groups = serde_saphyr::from_str(&format!(
            "top: {top}\nleft: {left}\nright: []\nbottom: []\n"
        ))
        .unwrap();
        assert!(
            groups.positions(&selections).is_err(),
            "布局包含重复、缺失或型号未声明的控件：{top} {left}"
        );
    }
}
