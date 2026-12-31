use chordsketch_chordpro::RenderOptions;

fn render(input: &str) -> String {
    chordsketch_render_html::render(input, &RenderOptions::new())
        .expect("within the size limit")
        .output
}

#[test]
fn when_a_line_starts_with_a_hash_it_is_not_printed() {
    let song = "{title: T}\n[C]one\n{soc}\n[G]two\n{eoc}\n{chorus}\n";
    let noted =
        "# memo\n{title: T}\n# memo\n[C]one\n{soc}\n# memo\n[G]two\n{eoc}\n{chorus}\n# memo\n";
    assert_eq!(render(noted), render(song));
    assert_ne!(render("{comment: shown}\n[C]one\n"), render("[C]one\n"));
}
