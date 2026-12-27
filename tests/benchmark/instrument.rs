pub fn replace(source: &mut String, anchor: &str, replacement: &str) {
    assert_eq!(
        source.matches(anchor).count(),
        1,
        "driver changed at {anchor}"
    );
    *source = source.replace(anchor, replacement);
}
