use chordsketch_chordpro::RenderOptions;
use chordsketch_chordpro::parse;
use chordsketch_chordpro::warning::WarningKind;
use chordsketch_render_text::render_songs;

#[test]
fn a_chord_left_without_a_diagram_is_reported() {
    for instrument in ["guitar", "ukulele", "piano"] {
        let song = parse(&format!("{{diagrams: {instrument}}}\n[Cmb6]one [Am]two")).unwrap();
        let result = render_songs(std::slice::from_ref(&song), &RenderOptions::new());
        let messages: Vec<_> = result
            .warnings
            .iter()
            .filter(|w| w.kind == WarningKind::UndrawableDiagram)
            .map(|w| w.message.as_str())
            .collect();
        assert_eq!(messages.len(), 1, "{instrument}: {messages:?}");
        assert!(messages[0].contains("Cmb6"), "{instrument}: {messages:?}");
    }
}
