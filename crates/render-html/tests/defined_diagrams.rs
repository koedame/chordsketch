use chordsketch_chordpro::RenderOptions;
use chordsketch_render_html::render;

fn diagrams(source: &str) -> usize {
    render(source, &RenderOptions::new())
        .expect("within the size limit")
        .output
        .matches("<figure class=\"chord-diagram-container\">")
        .count()
}

#[test]
fn a_definition_copying_a_built_in_chord_is_drawn_where_it_stands() {
    assert_eq!(diagrams("{define: Mine copy Am}"), 1);
}

#[test]
fn a_definition_without_a_shape_keeps_the_built_in_diagram() {
    assert_eq!(
        diagrams("{define: Am display Aminor}\n{diagrams}\n[Am]one"),
        1
    );
}

#[test]
fn a_recalled_chorus_draws_its_definition_again() {
    let source = "{start_of_chorus}\n{define: Mine copy Am}\nla\n{end_of_chorus}\n{chorus}";
    assert_eq!(diagrams(source), 2);
}
