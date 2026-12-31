use chordsketch_chordpro::FormatOptions;
use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::convert_abc;
use chordsketch_chordpro::format_chordpro;

fn fmt(input: &str) -> String {
    format_chordpro(input, &FormatOptions::default())
}

#[test]
fn when_fmt_meets_a_verbatim_section_it_leaves_the_content_as_written() {
    for (start, end) in [
        ("start_of_textblock", "end_of_textblock"),
        ("sot", "eot"),
        ("sog", "eog"),
        ("start_of_abc", "end_of_abc"),
        ("start_of_ly", "end_of_ly"),
        ("start_of_svg", "end_of_svg"),
        ("sot-guitar", "eot-guitar"),
        ("sot", "  {eot}"),
    ] {
        let body = "{t: X}\n{soc}\n[am]lower  \n\n\n{end_of_chorus}\n# note\n";
        let end = if end.starts_with(' ') {
            end.to_string()
        } else {
            format!("{{{end}}}")
        };
        let input = format!("{{{start}}}\n{body}{end}\n[am]after\n");
        let out = fmt(&input);
        assert!(out.contains(body), "{start}: {out:?}");
        assert!(out.ends_with("[Am]after\n"), "{start}: {out:?}");
    }
}

#[test]
fn when_fmt_meets_attributes_or_a_directive_without_a_colon_it_changes_only_the_name() {
    for (input, expected) in [
        (
            "{start_of_grid label=\"Intro\"}\n",
            "{start_of_grid label=\"Intro\"}\n",
        ),
        (
            "{sog shape=\"4x4\" label=\"A B\"}\n",
            "{start_of_grid shape=\"4x4\" label=\"A B\"}\n",
        ),
        ("{soc}Hello World{eoc}\n", "{soc}Hello World{eoc}\n"),
        ("{t My Song}\n", "{title My Song}\n"),
        (
            "{image src=\"Photos/My Pic.PNG\" width=100}\n",
            "{image src=\"Photos/My Pic.PNG\" width=100}\n",
        ),
        ("{Comment This Is Text}\n", "{comment This Is Text}\n"),
        (
            "{define Am base-fret 1 frets X 0 2 2 1 0}\n",
            "{define Am base-fret 1 frets X 0 2 2 1 0}\n",
        ),
        ("{X_My_Directive Foo}\n", "{X_My_Directive Foo}\n"),
    ] {
        assert_eq!(fmt(input), expected, "{input:?}");
    }
}

#[test]
fn when_fmt_capitalises_a_chord_it_changes_only_the_root_and_bass_letters() {
    for (input, expected) in [
        ("[Cminor]", "[Cminor]"),
        ("[cmin7]", "[Cmin7]"),
        ("[c+]", "[C+]"),
        ("[am/g]", "[Am/G]"),
        ("[(am)]", "[(Am)]"),
        ("[c on e]", "[C on E]"),
        ("[all]", "[all]"),
    ] {
        assert_eq!(fmt(&format!("{input}x\n")), format!("{expected}x\n"));
    }
}

#[test]
fn when_a_config_file_starts_with_a_bom_it_is_read() {
    let config = Config::parse("\u{feff}{\"settings\": {\"transpose\": 2}}").unwrap();
    assert_eq!(config.get_path("settings.transpose").as_f64(), Some(2.0));
}

#[test]
fn when_abc_has_a_text_annotation_it_does_not_become_a_chord() {
    for annotation in ["\"^D.C.\"", "^\"D.C.\"", "\"_D.C.\""] {
        let out = convert_abc(&format!("X:1\nK:C\n\"Am\"{annotation}CD\n"));
        assert!(out.contains("[*D.C.]"), "{annotation}: {out}");
        assert!(out.contains("[Am]"), "{annotation}: {out}");
        assert!(!out.contains("[D.C.]"), "{annotation}: {out}");
    }
}
