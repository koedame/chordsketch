use chordsketch_chordpro::{convert_plain_text, song_to_chordpro};

fn imported(input: &str) -> String {
    song_to_chordpro(&convert_plain_text(input))
}

#[test]
fn when_lyrics_are_japanese_chords_attach_at_the_same_display_column() {
    assert_eq!(
        imported("C        G       Am\nこんにちは世界のみんな\n"),
        "[C]こんにち[G]は世界の[Am]みんな\n"
    );
}

#[test]
fn when_a_chord_line_is_aligned_with_ideographic_spaces_every_chord_stays() {
    assert_eq!(
        imported("C\u{3000}\u{3000}\u{3000}\u{3000}G\nこんにちは世界\n"),
        "[C]こんにち[G]は世界\n"
    );
}

#[test]
fn when_columns_are_aligned_with_tabs_chords_attach_at_the_tab_stop() {
    assert_eq!(imported("Am\tG\nHello\tworld\n"), "[Am]Hello\t[G]world\n");
}

#[test]
fn when_a_chord_line_holds_other_words_they_stay_as_annotations() {
    assert_eq!(
        imported("Am   G  (x2)\nLa la la\n"),
        "[Am]La la[G] la[*(x2)]\n"
    );
    assert_eq!(imported("C | G | Am | F\n"), "[C][*|][G][*|][Am][*|][F]\n");
}

#[test]
fn when_a_chord_line_has_unicode_accidentals_or_no_chord_it_is_a_chord_line() {
    assert_eq!(imported("C#m7   E♭   F♯\n"), "[C#m7][E♭][F♯]\n");
    assert_eq!(imported("N.C.   Am  G/B\n"), "[N.C.][Am][G/B]\n");
}

#[test]
fn when_a_chord_line_uses_on_or_parentheses_it_stays_a_chord_line() {
    assert_eq!(imported("ConE  C7(b9)  C-7\n"), "[ConE][C7(b9)][C-7]\n");
}
