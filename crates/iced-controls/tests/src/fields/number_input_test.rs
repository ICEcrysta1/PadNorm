use super::parse_finite_number;

#[test]
fn accepts_trimmed_finite_numbers() {
    assert_eq!(parse_finite_number("  -2.5\t"), Some(-2.5));
    assert_eq!(parse_finite_number(".5"), Some(0.5));
    assert_eq!(parse_finite_number("1.25e2"), Some(125.0));
}

#[test]
fn ignores_unfinished_invalid_and_non_finite_input() {
    for value in [
        "", " ", "-", ".", "-.", "2e", "1,2", "NaN", "inf", "-inf", "1e100",
    ] {
        assert_eq!(parse_finite_number(value), None, "{value:?}");
    }
}
