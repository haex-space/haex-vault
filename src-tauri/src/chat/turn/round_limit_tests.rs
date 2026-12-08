use super::*;

#[test]
fn a_whole_number_in_range_is_taken() {
    assert_eq!(parse_tool_rounds("1"), Some(1));
    assert_eq!(parse_tool_rounds("30"), Some(30));
    assert_eq!(parse_tool_rounds("200"), Some(200));
}

#[test]
fn anything_else_is_refused() {
    for value in ["", "0", "201", "-5", "3.5", "030", " 30", "30 ", "many"] {
        assert_eq!(parse_tool_rounds(value), None, "{value:?}");
        assert!(!is_valid_tool_rounds(value), "{value:?}");
    }
}
