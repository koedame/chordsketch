#![no_main]

use chordsketch_ireal::{IrealSong, irealb_serialize, irealbook_serialize, json::FromJson};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(song) = chordsketch_ireal::parse(input) {
        let _ = irealb_serialize(&song);
    }
    if let Ok((songs, name)) = chordsketch_ireal::parse_collection(input) {
        let _ = irealbook_serialize(&songs, name.as_deref());
    }
    if let Ok(song) = IrealSong::from_json_str(input) {
        let _ = irealb_serialize(&song);
    }
});
