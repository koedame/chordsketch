use chordsketch_render_pdf::try_render;

#[test]
fn when_a_line_starts_with_a_hash_it_is_not_printed() {
    let song = "{title: T}\n[C]one\n{soc}\n[G]two\n{eoc}\n{chorus}\n";
    let noted =
        "# memo\n{title: T}\n# memo\n[C]one\n{soc}\n# memo\n[G]two\n{eoc}\n{chorus}\n# memo\n";
    assert_eq!(try_render(noted), try_render(song));
    assert_ne!(
        try_render("{comment: shown}\n[C]one\n"),
        try_render("[C]one\n")
    );
}
