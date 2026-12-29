use chordsketch_ireal::{
    Bar, BarChord, BeatPosition, Chord, ChordQuality, ChordRoot, ChordSize, Ending, IrealSong,
    Section, SectionLabel, StaffText, TimeSignature,
};

fn chart(edit: impl FnOnce(&mut IrealSong)) -> IrealSong {
    let chord = Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Major);
    let mut bar = Bar::new();
    bar.chords = vec![BarChord::played(
        chord,
        BeatPosition::on_beat(1).unwrap(),
        ChordSize::Default,
    )];
    let mut section = Section::new(SectionLabel::Letter('A'));
    section.bars = vec![bar];
    let mut song = IrealSong::new();
    song.title = "Title".into();
    song.composer = Some("Composer".into());
    song.style = Some("Style".into());
    song.sections = vec![section];
    edit(&mut song);
    song
}

fn quality(shorthand: &str) -> IrealSong {
    chart(|song| {
        song.sections[0].bars[0].chords[0].chord.quality = ChordQuality::Custom(shorthand.into());
    })
}

pub fn pairs_differing_only_in_text() -> Vec<(&'static str, IrealSong, IrealSong)> {
    vec![
        (
            "title",
            chart(|s| s.title = "Blue".into()),
            chart(|s| s.title = "Gold".into()),
        ),
        (
            "composer",
            chart(|s| s.composer = Some("Blue".into())),
            chart(|s| s.composer = Some("Gold".into())),
        ),
        (
            "style",
            chart(|s| s.style = Some("Blue".into())),
            chart(|s| s.style = Some("Gold".into())),
        ),
        (
            "Japanese title",
            chart(|s| s.title = "\u{591C}\u{7A7A}".into()),
            chart(|s| s.title = "\u{671D}\u{65E5}".into()),
        ),
        (
            "Japanese composer",
            chart(|s| s.composer = Some("\u{591C}\u{7A7A}".into())),
            chart(|s| s.composer = Some("\u{671D}\u{65E5}".into())),
        ),
        (
            "chord root",
            chart(|_| {}),
            chart(|s| {
                s.sections[0].bars[0].chords[0].chord.root = ChordRoot::natural('G').unwrap();
            }),
        ),
        ("flat and sharp", quality("b9"), quality("#9")),
        (
            "major seventh and half diminished",
            quality("^7"),
            quality("h7"),
        ),
        ("diminished and minor", quality("o7"), quality("-7")),
        ("triangle", quality("\u{25B3}7"), quality("7")),
        (
            "time signature",
            chart(|s| s.time_signature = TimeSignature::new(3, 4).unwrap()),
            chart(|s| s.time_signature = TimeSignature::new(5, 8).unwrap()),
        ),
        (
            "section label",
            chart(|_| {}),
            chart(|s| s.sections[0].label = SectionLabel::Letter('B')),
        ),
        (
            "ending number",
            chart(|s| s.sections[0].bars[0].ending = Ending::new(1)),
            chart(|s| s.sections[0].bars[0].ending = Ending::new(2)),
        ),
        (
            "staff text",
            chart(|s| s.sections[0].bars[0].staff_texts = vec![StaffText::plain("Blue")]),
            chart(|s| s.sections[0].bars[0].staff_texts = vec![StaffText::plain("Gold")]),
        ),
    ]
}
