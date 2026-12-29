//! The versioned JSON document the language bindings exchange.

use chordsketch_ireal::json::{DocumentError, collection_from_json, collection_to_json};
use chordsketch_ireal::{
    Bar, IrealSong, Section, SectionLabel, StaffText, irealb_serialize, irealbook_serialize, parse,
    parse_collection, serialize_collection, serialize_open_protocol,
};

fn song(title: &str) -> IrealSong {
    let mut song = IrealSong::new();
    song.title = title.to_string();
    song
}

#[test]
fn a_collection_is_written_as_a_versioned_document() {
    let expected = concat!(
        r#"{"formatVersion":1,"name":"Set","songs":[{"title":"A","composer":null,"style":null,"#,
        r#""key_signature":{"root":{"note":"C","accidental":"natural"},"mode":"major"},"#,
        r#""time_signature":{"numerator":4,"denominator":4},"tempo":null,"transpose":0,"#,
        r#""sections":[]}]}"#,
    );
    assert_eq!(collection_to_json(&[song("A")], Some("Set")), expected);
}

#[test]
fn a_document_reads_back_with_every_song_and_the_name() {
    let songs = vec![song("A"), song("B")];
    let (read, name) = collection_from_json(&collection_to_json(&songs, Some("Set"))).unwrap();
    assert_eq!(read, songs);
    assert_eq!(name.as_deref(), Some("Set"));
}

#[test]
fn a_document_of_a_newer_or_missing_version_is_rejected_naming_the_supported_one() {
    for input in [
        r#"{"name":null,"songs":[]}"#,
        r#"{"formatVersion":2,"name":null,"songs":[]}"#,
        r#"{"formatVersion":"1","name":null,"songs":[]}"#,
    ] {
        let error = collection_from_json(input).unwrap_err();
        assert!(
            matches!(error, DocumentError::UnsupportedVersion { .. }),
            "{input}: {error}"
        );
        assert!(
            error.to_string().contains("formatVersion 1"),
            "{input}: {error}"
        );
    }
}

#[test]
fn a_document_without_songs_is_rejected() {
    let error = collection_from_json(r#"{"formatVersion":1,"name":null,"songs":[]}"#).unwrap_err();
    assert!(matches!(error, DocumentError::Json(_)), "{error}");
}

#[test]
fn a_document_with_an_unknown_member_is_read_without_it() {
    let json = collection_to_json(&[song("A")], None).replacen('{', r#"{"extra":1,"#, 1);
    let (read, name) = collection_from_json(&json).unwrap();
    assert_eq!(read, vec![song("A")]);
    assert_eq!(name, None);
}

#[test]
fn a_single_unnamed_song_is_serialized_as_irealb_and_more_as_irealbook() {
    assert!(serialize_collection(&[song("A")], None).starts_with("irealb://"));
    assert!(serialize_collection(&[song("A")], Some("Set")).starts_with("irealbook://"));
    assert!(serialize_collection(&[song("A"), song("B")], None).starts_with("irealbook://"));
}

#[test]
fn an_unnamed_collection_keeps_its_last_song() {
    let url = irealbook_serialize(&[song("A"), song("B")], None);
    let (songs, name) = parse_collection(&url).unwrap();
    let titles: Vec<&str> = songs.iter().map(|song| song.title.as_str()).collect();
    assert_eq!(titles, ["A", "B"]);
    assert_eq!(name, None);
}

#[test]
fn a_playlist_name_with_equals_signs_does_not_split_the_collection() {
    let url = irealbook_serialize(&[song("A"), song("B")], Some("x===y"));
    let (songs, name) = parse_collection(&url).unwrap();
    assert_eq!(songs.len(), 2);
    assert_eq!(name.as_deref(), Some("x\u{FF1D}\u{FF1D}\u{FF1D}y"));
}

#[test]
fn an_equals_sign_in_the_chart_or_the_title_does_not_lose_the_song() {
    let mut song = song("x=y");
    let mut bar = Bar::new();
    bar.staff_texts.push(StaffText::plain("a=b"));
    let mut section = Section::new(SectionLabel::Custom("=x".to_string()));
    section.bars.push(bar);
    song.sections.push(section);
    for url in [irealb_serialize(&song), serialize_open_protocol(&song)] {
        let read = parse(&url).unwrap();
        assert_eq!(read.title, "x\u{FF1D}y", "{url}");
        assert_eq!(read.sections.len(), 1, "{url}");
        assert_eq!(
            read.sections[0].label,
            SectionLabel::Custom("\u{FF1D}".to_string())
        );
        assert_eq!(
            read.sections[0].bars[0].staff_texts,
            vec![StaffText::plain("a\u{FF1D}b")]
        );
    }
}

#[test]
fn a_document_longer_than_the_single_node_limit_reads_back() {
    let songs: Vec<IrealSong> = (0..8)
        .map(|_| song(&"x".repeat(chordsketch_ireal::json::MAX_STRING_CHARS)))
        .collect();
    let json = collection_to_json(&songs, None);
    assert!(json.len() > chordsketch_ireal::json::MAX_INPUT_BYTES);
    assert_eq!(collection_from_json(&json).unwrap().0, songs);
}
