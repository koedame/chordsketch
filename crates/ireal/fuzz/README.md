# Fuzzing the iReal Pro parser

A cargo-fuzz target for `chordsketch-ireal`: `irealb://` and `irealbook://`
URLs, and the JSON form of a song. This directory is its own workspace root, so
`libfuzzer-sys` never reaches the main workspace or its lockfile, and it needs a
nightly toolchain for the sanitizer instrumentation.

```bash
cargo install cargo-fuzz --version 0.13.2 --locked
# from the repository root, seeding the corpus from the parser fixtures
mkdir -p crates/ireal/fuzz/corpus/ireal
find crates/ireal/tests/fixtures -type f | while read -r f; do
  cp "$f" "crates/ireal/fuzz/corpus/ireal/$(printf '%s' "$f" | tr '/' '_')"
done
cargo +nightly fuzz run ireal --fuzz-dir crates/ireal/fuzz --target-dir target/fuzz \
  -- -dict=crates/ireal/fuzz/ireal.dict -max_total_time=300 -timeout=10 -rss_limit_mb=2048
```

A crash is written to `crates/ireal/fuzz/artifacts/ireal/`. Reproduce it with
`cargo +nightly fuzz run ireal --fuzz-dir crates/ireal/fuzz <file>`, then fix the
parser and add a regression test to `crates/ireal/tests/`.
