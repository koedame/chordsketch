use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::parse;
use chordsketch_chordpro::warning::WarningKind;
use chordsketch_render_text::render_song_with_warnings;

#[test]
fn a_chord_left_without_a_diagram_is_reported() {
    for instrument in ["guitar", "ukulele", "piano"] {
        let song = parse(&format!("{{diagrams: {instrument}}}\n[Cmb6]one [Am]two")).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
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
