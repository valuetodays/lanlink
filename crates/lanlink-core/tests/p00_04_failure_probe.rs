#[test]
fn controlled_assertion_failure() {
    assert_eq!(lanlink_core::version_line(), "intentional P00.04 mismatch");
}
