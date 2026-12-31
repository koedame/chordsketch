#![no_main]

use chordsketch_convert::musicxml::{from_musicxml, to_musicxml};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(imported) = from_musicxml(input) {
        let _ = to_musicxml(&imported.output);
    }
});
