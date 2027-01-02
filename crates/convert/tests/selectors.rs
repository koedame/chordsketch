//! A conversion out of ChordPro takes the parts of the song that the default
//! configuration, with the song's own overrides, selects.

use chordsketch_chordpro::parse;
use chordsketch_convert::chordpro_to_ireal;
use chordsketch_convert::musicxml::to_musicxml;
use chordsketch_convert::strings::chordpro_text_to_irealb;

const SOURCE: &str = "{title: T}\n{title-piano: For piano}\n\
    {start_of_chorus-piano}\n[F]keys\n{end_of_chorus}\n\
    {start_of_verse-guitar}\n[C]strings\n{end_of_verse}";
const FOR_GUITAR: &str = "{title: T}\n#\n#\n#\n#\n\
    {start_of_verse}\n[C]strings\n{end_of_verse}";
const FOR_PIANO: &str = "{title: T}\n{title: For piano}\n\
    {start_of_chorus}\n[F]keys\n{end_of_chorus}\n#\n#\n#";
const PIANO_OVERRIDE: &str = "{+config.instrument.type: piano}\n";

fn cases() -> [(String, String); 2] {
    [
        (SOURCE.to_string(), FOR_GUITAR.to_string()),
        (
            format!("{PIANO_OVERRIDE}{SOURCE}"),
            format!("{PIANO_OVERRIDE}{FOR_PIANO}"),
        ),
    ]
}

#[test]
fn when_a_song_has_selectors_the_ireal_conversion_applies_them() {
    for (source, expected) in cases() {
        let convert = |text: &str| chordpro_to_ireal(&parse(text).unwrap()).unwrap();
        assert_eq!(convert(&source).output, convert(&expected).output);
        assert_eq!(
            chordpro_text_to_irealb(&source).unwrap().output,
            chordpro_text_to_irealb(&expected).unwrap().output
        );
    }
}

#[test]
fn when_a_song_has_selectors_the_musicxml_conversion_applies_them() {
    for (source, expected) in cases() {
        let convert = |text: &str| to_musicxml(&parse(text).unwrap()).output;
        assert_eq!(convert(&source), convert(&expected));
    }
}
