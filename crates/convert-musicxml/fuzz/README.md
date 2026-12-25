# Fuzzing the MusicXML importer

A cargo-fuzz target for `chordsketch-convert-musicxml`: it imports the input and
exports the result again. This directory is its own workspace root, so
`libfuzzer-sys` never reaches the main workspace or its lockfile, and it needs a
nightly toolchain for the sanitizer instrumentation.

```bash
cargo install cargo-fuzz --version 0.13.2 --locked
# from the repository root, seeding the corpus from the importer fixtures
mkdir -p crates/convert-musicxml/fuzz/corpus/musicxml
cp crates/convert-musicxml/tests/fixtures/*.xml crates/convert-musicxml/fuzz/corpus/musicxml/
cargo +nightly fuzz run musicxml --fuzz-dir crates/convert-musicxml/fuzz --target-dir target/fuzz \
  -- -dict=crates/convert-musicxml/fuzz/musicxml.dict -max_total_time=300 -timeout=10 -rss_limit_mb=2048
```

A crash is written to `crates/convert-musicxml/fuzz/artifacts/musicxml/`. Reproduce it
with `cargo +nightly fuzz run musicxml --fuzz-dir crates/convert-musicxml/fuzz <file>`,
then fix the importer and add a regression test to `crates/convert-musicxml/tests/`.
