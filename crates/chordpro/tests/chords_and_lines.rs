use chordsketch_chordpro::ChordQuality;
use chordsketch_chordpro::FormatOptions;
use chordsketch_chordpro::ast::Line;
use chordsketch_chordpro::chord_tones;
use chordsketch_chordpro::format_chordpro;
use chordsketch_chordpro::parse;
use chordsketch_chordpro::parse_chord;
use chordsketch_chordpro::transpose::transpose;

fn fmt(input: &str) -> String {
    format_chordpro(input, &FormatOptions::default())
}

fn lyrics_text(input: &str) -> Vec<String> {
    parse(input)
        .unwrap()
        .lines
        .iter()
        .filter_map(|line| match line {
            Line::Lyrics(l) => Some(
                l.segments
                    .iter()
                    .map(|s| match &s.chord {
                        Some(c) => format!("[{}]{}", c.name(), s.text()),
                        None => s.text().to_string(),
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

fn comments(input: &str) -> Vec<String> {
    parse(input)
        .unwrap()
        .lines
        .iter()
        .filter_map(|line| match line {
            Line::Comment(_, text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn transposed(chord: &str) -> String {
    let song = parse(&format!("[{chord}]x\n")).unwrap();
    let out = transpose(&song, 2);
    let Line::Lyrics(line) = &out.lines[0] else {
        panic!("expected a lyrics line");
    };
    line.segments[0].chord.as_ref().unwrap().name().to_string()
}

#[test]
fn when_a_directive_value_holds_braces_the_whole_value_is_read() {
    assert_eq!(
        comments("{comment: use {title} to set the title}\n"),
        ["use {title} to set the title"]
    );
    assert_eq!(comments("{c: Key %{key}, done}\n"), ["Key %{key}, done"]);
    assert_eq!(
        lyrics_text("{define: Am base-fret 1 frets x 0 2 2 1 0 format=\"%{root}m7\"}\n[Am]la\n"),
        ["[Am]la"]
    );
    assert_eq!(comments("{c: a { b}\n"), ["a { b"]);
    assert_eq!(comments("{c: a}{c: b}\n"), ["a", "b"]);
    assert_eq!(
        fmt("{c:use {title} here}\n"),
        "{comment: use {title} here}\n"
    );
}

#[test]
fn when_a_verbatim_end_directive_has_a_selector_the_section_closes() {
    assert_eq!(
        lyrics_text("{sot}\ne|--0--|\n{eot-guitar}\n[C]After\n"),
        ["e|--0--|", "[C]After"]
    );
}

#[test]
fn when_spaces_follow_a_directive_no_lyrics_line_appears() {
    let song = parse("{title: T}  \n{soc}\t\n[C]La\n{eoc}  ").unwrap();
    let lyrics = song
        .lines
        .iter()
        .filter(|l| matches!(l, Line::Lyrics(_)))
        .count();
    assert_eq!(lyrics, 1, "{:?}", song.lines);
}

#[test]
fn when_a_line_is_indented_before_a_directive_it_is_a_directive() {
    assert_eq!(
        lyrics_text("  {sot}\ne|--|\n  {eot}\n[C]after\n"),
        ["e|--|", "[C]after"]
    );
    assert_eq!(
        parse("  {title: T}\n").unwrap().metadata.title.as_deref(),
        Some("T")
    );
    assert_eq!(lyrics_text("  {not closed\n"), ["  {not closed"]);
}

#[test]
fn when_a_line_ends_with_a_backslash_it_continues_on_the_next_line() {
    assert_eq!(lyrics_text("[C]one \\\n    two\n"), ["[C]one two"]);
    assert_eq!(comments("{c: one \\\r\n  two}\n"), ["one two"]);
    assert_eq!(
        lyrics_text("{sot}\ne|--\\\nB|--\n{eot}\n"),
        ["e|--\\", "B|--"]
    );
}

#[test]
fn when_brackets_hold_a_word_transposing_leaves_it_alone() {
    for word in [
        "Coda",
        "Fine",
        "Bridge",
        "D.C. al Coda",
        "C - G",
        "Am or C",
        "Bass",
        "Drums",
        "End",
        "Ad lib",
        "Break",
        "Fill",
        "C##",
        "Cbb",
    ] {
        assert_eq!(transposed(word), word);
        assert!(parse_chord(word).is_none(), "{word}");
    }
}

#[test]
fn when_a_chord_is_written_in_a_known_way_it_is_transposed() {
    for chord in [
        "C",
        "Cm",
        "C-",
        "C-7",
        "C-5",
        "C-9",
        "C-^7",
        "C^",
        "C^7",
        "C^9",
        "Cø",
        "Cø7",
        "CØ7",
        "C°",
        "C°7",
        "Co7",
        "Cº",
        "Ch7",
        "Cmaj7(#11)",
        "C7alt",
        "Calt",
        "Csus",
        "Csus4",
        "Csus2",
        "Csus2/4",
        "C6/9",
        "C69",
        "C7/9",
        "Cadd9",
        "C(add9)",
        "Cm7-5",
        "Cm7b5",
        "Cm7(b5)",
        "C7-9",
        "C7+9",
        "C7(+9)",
        "C+5",
        "C7+5",
        "CM7",
        "C7M",
        "CM9",
        "C△7",
        "CΔ9",
        "C∆7",
        "Cmaj7",
        "CMaj7",
        "CMA7",
        "Cma7",
        "Cmi7",
        "Cmin7",
        "Cminor",
        "Cmajor7",
        "CmM7",
        "Cm(maj7)",
        "C(b5)",
        "C7(b9,#11,13)",
        "C7 (b9)",
        "C7(9 11)",
        "C13b9#11",
        "C7♭9",
        "C♯m",
        "C5",
        "C2",
        "C4",
        "Cdim",
        "Cdim7",
        "Caug",
        "Caug7",
        "C+",
        "C+7",
        "C+M7",
        "C7+",
        "C(omit3)",
        "Cno3",
        "C7sus4(b9)",
        "Cm6",
        "Cmadd9",
        "C7(13)",
        "C*",
        "C'",
        "C!",
        "C>",
        "C~",
        "C.",
        "C?",
        "C†",
        "Cdom7",
    ] {
        assert!(parse_chord(chord).is_some(), "{chord}");
        let out = transposed(chord);
        assert!(out.starts_with('D'), "{chord} -> {out}");
    }
}

#[test]
fn when_a_slash_chord_is_written_with_on_both_notes_move() {
    for (chord, expected) in [
        ("C on E", "D on F#"),
        ("ConE", "DonF#"),
        ("C(onE)", "D(onF#)"),
        ("Dm7onG", "Em7onA"),
        ("C/onE", "D/onF#"),
        ("C/E", "D/F#"),
    ] {
        assert_eq!(transposed(chord), expected);
    }
}

#[test]
fn when_a_chord_is_wrapped_in_parentheses_or_spaces_it_is_transposed() {
    for (chord, expected) in [
        ("(Am)", "(Bm)"),
        ("A/C# ", "B/D# "),
        (" Am7", " Bm7"),
        ("(C on E)", "(D on F#)"),
    ] {
        assert_eq!(transposed(chord), expected);
    }
}

#[test]
fn when_a_chord_uses_a_minus_or_caret_it_reads_as_minor_or_major_seventh() {
    assert_eq!(parse_chord("C-").unwrap().quality, ChordQuality::Minor);
    assert_eq!(parse_chord("C-7").unwrap().quality, ChordQuality::Minor);
    assert_eq!(chord_tones("C-7"), chord_tones("Cm7"));
    assert_eq!(chord_tones("C^7"), chord_tones("Cmaj7"));
    assert_eq!(chord_tones("C^9"), chord_tones("Cmaj9"));
    assert_eq!(chord_tones("C△7"), chord_tones("Cmaj7"));
    assert_eq!(chord_tones("C-^7"), chord_tones("CmM7"));
    assert_eq!(chord_tones("CM9"), chord_tones("Cmaj9"));
    assert_eq!(chord_tones("Cm7-5"), chord_tones("Cm7b5"));
    assert_eq!(chord_tones("C-5"), chord_tones("C(b5)"));
    assert_eq!(chord_tones("C7+9"), chord_tones("C7#9"));
    assert_eq!(chord_tones("Cø"), chord_tones("Cm7b5"));
    assert_eq!(chord_tones("Co7"), chord_tones("Cdim7"));
    assert_eq!(chord_tones("Cminor"), chord_tones("Cm"));
}

#[test]
fn words_made_of_a_note_letter_and_o_are_not_chords() {
    for word in ["Doom", "Foo", "Bom", "Gom", "Cooo", "Dmom"] {
        assert_eq!(parse_chord(word), None, "{word} is not a chord");
    }
    for chord in [
        "Co",
        "Co7",
        "C\u{b0}7",
        "C\u{f8}7",
        "Bbo7",
        "Comaj7",
        "C\u{b0}maj7",
        "C\u{b0}(maj7)",
    ] {
        assert!(parse_chord(chord).is_some(), "{chord} is a chord");
    }
}
