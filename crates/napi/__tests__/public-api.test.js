"use strict";

// Public-API integration tests for the @chordsketch/node NAPI binding.
//
// Each test loads the compiled `.node` artifact (produced by `npm run build`
// or the napi CI job) and exercises one documented function. The suite
// together covers every #[napi] item declared in `crates/napi/src/lib.rs`
// and mirrored in `crates/napi/index.d.ts`.
//
// Complements `warning-routing.test.js`, which covers the
// Rust-eprintln-to-stderr path via spawned child processes.

const fs = require("fs");
const path = require("path");

function findNodeFile() {
  const dir = path.join(__dirname, "..");
  const files = fs.readdirSync(dir).filter((f) => f.endsWith(".node"));
  if (files.length !== 1) {
    throw new Error(
      `Expected exactly 1 .node file in ${dir}, found ${files.length}: ${files.join(", ")}`
    );
  }
  return path.join(dir, files[0]);
}

const MINIMAL = "{title: Test}\n[C]Hello";

describe("NAPI public API surface", () => {
  let m;

  beforeAll(() => {
    m = require(findNodeFile());
  });

  test("version() returns a non-empty string", () => {
    const v = m.version();
    expect(typeof v).toBe("string");
    expect(v.length).toBeGreaterThan(0);
  });

  test("renderText() renders the title into plain text", () => {
    const out = m.renderText(MINIMAL);
    expect(typeof out).toBe("string");
    expect(out).toContain("Test");
    expect(out).toContain("Hello");
  });

  test("renderText({ transpose: 2 }) returns non-empty text", () => {
    const out = m.renderText(MINIMAL, { transpose: 2 });
    expect(typeof out).toBe("string");
    expect(out).toContain("Test");
  });

  test("renderText({ config: 'guitar' }) accepts preset names", () => {
    const out = m.renderText(MINIMAL, { config: "guitar" });
    expect(typeof out).toBe("string");
    expect(out).toContain("Test");
  });

  test("renderHtml() renders the title into HTML", () => {
    const out = m.renderHtml(MINIMAL);
    expect(typeof out).toBe("string");
    expect(out).toContain("Test");
    // Sanity: output should at least contain an HTML structural marker, not
    // be an arbitrary string.
    expect(out).toMatch(/<!DOCTYPE|<html|<body/i);
  });

  test("renderHtml({ transpose: 1 }) returns HTML", () => {
    const out = m.renderHtml(MINIMAL, { transpose: 1 });
    expect(typeof out).toBe("string");
    expect(out).toContain("Test");
  });

  test("renderPdf() returns a Buffer starting with the PDF magic header", () => {
    const pdf = m.renderPdf(MINIMAL);
    expect(Buffer.isBuffer(pdf)).toBe(true);
    expect(pdf.length).toBeGreaterThan(4);
    expect(pdf.slice(0, 4).toString("utf8")).toBe("%PDF");
  });

  test("renderPdf({ transpose: 2 }) returns a PDF Buffer", () => {
    const pdf = m.renderPdf(MINIMAL, { transpose: 2 });
    expect(Buffer.isBuffer(pdf)).toBe(true);
    expect(pdf.slice(0, 4).toString("utf8")).toBe("%PDF");
  });

  test("validate() returns an empty array for a well-formed document", () => {
    const errs = m.validate(MINIMAL);
    expect(Array.isArray(errs)).toBe(true);
    expect(errs).toHaveLength(0);
  });

  test("validate() returns at least one ValidationError for a broken document", () => {
    // Unterminated chord bracket — parser rejects this.
    const errs = m.validate("{title: T}\n[G");
    expect(Array.isArray(errs)).toBe(true);
    expect(errs.length).toBeGreaterThan(0);
    // Rust returns `Vec<ValidationError>` after #1990, matching the
    // `ValidationError[]` declaration in `crates/napi/index.d.ts`.
    for (const e of errs) {
      expect(typeof e.line).toBe("number");
      expect(typeof e.column).toBe("number");
      expect(typeof e.message).toBe("string");
      expect(e.line).toBeGreaterThanOrEqual(1);
      expect(e.column).toBeGreaterThanOrEqual(1);
      expect(e.message.length).toBeGreaterThan(0);
    }
  });

  test("chordDiagramSvg surfaces a song-level voicing not in the built-in db", () => {
    expect(m.chordDiagramSvg("Xyzzy", "guitar")).toBeNull();
    const svg = m.chordDiagramSvg("Xyzzy", "guitar", {
      defines: [{ name: "Xyzzy", raw: "base-fret 1 frets 3 3 0 0 1 3" }],
    });
    expect(typeof svg).toBe("string");
    expect(svg).toContain("<svg");
  });

  test("diagramPitches sounds the voicing of a define", () => {
    const pitches = m.diagramPitches("Xyzzy", "guitar", {
      defines: [{ name: "Xyzzy", raw: "base-fret 1 frets 3 3 0 0 1 3" }],
    });
    expect(Buffer.isBuffer(pitches)).toBe(true);
    expect(pitches.length).toBe(6);
  });

  test("a malformed define is rejected with its index", () => {
    expect(() => m.chordDiagramSvg("C", "guitar", { defines: [["C", "frets x"]] })).toThrow(
      /defines\[0\] must be \{ name, raw \}/,
    );
  });

  test("orientation horizontal marks the class", () => {
    const svg = m.chordDiagramSvg("Am", "guitar", { orientation: "horizontal" });
    expect(svg).toContain("chord-diagram-horizontal");
  });

  test("a null orientation and compact: false render the default diagram", () => {
    const bare = m.chordDiagramSvg("Am", "guitar");
    expect(m.chordDiagramSvg("Am", "guitar", { orientation: null, compact: false })).toBe(bare);
    expect(m.chordDiagramSvg("Am", "guitar", { orientation: "vertical" })).toBe(bare);
  });

  test("compact renders a different, smaller diagram", () => {
    const regular = m.chordDiagramSvg("Am", "guitar");
    const compact = m.chordDiagramSvg("Am", "guitar", { compact: true });
    expect(compact).toContain("<svg");
    expect(compact).not.toBe(regular);
  });

  test("defines, orientation and compact combine", () => {
    const svg = m.chordDiagramSvg("Bm", "guitar", {
      defines: [{ name: "Bm", raw: "base-fret 2 frets 1 3 4 4 3 1" }],
      orientation: "horizontal",
      compact: true,
    });
    expect(svg).toContain("chord-diagram-horizontal");
  });

  test("parseChordpro returns the AST as JSON", () => {
    const document = JSON.parse(m.parseChordpro(MINIMAL));
    expect(document.formatVersion).toBe(1);
    expect(document.songs[0].metadata.title).toBe("Test");
    expect(Array.isArray(document.songs[0].lines)).toBe(true);
  });

  test("parseChordpro keeps every song", () => {
    const document = JSON.parse(m.parseChordpro("{title: One}\n{new_song}\n{title: Two}"));
    expect(document.songs.map((song) => song.metadata.title)).toEqual(["One", "Two"]);
  });

  test("parseChordproWithWarnings reports warnings and the transposed key", () => {
    const result = m.parseChordproWithWarnings("{key: C}\n{capo: 99}\n[C]Hi", { transpose: 2 });
    expect(JSON.parse(result.ast).songs[0].transposedKey).toBe("D major");
    expect(result.warnings.map((w) => w.kind)).toContain("invalid-capo");
  });

  test("chordTypography returns the spans of a chord", () => {
    const chord = JSON.stringify({
      root: { note: "C", accidental: "natural" },
      quality: { kind: "minor7" },
      bass: null,
    });
    expect(JSON.parse(m.chordTypography(chord)).spans.length).toBeGreaterThan(0);
    expect(() => m.chordTypography("not json")).toThrow(
      expect.objectContaining({ code: "InvalidArgument" }),
    );
  });

  test("listDirectives and directiveValueOptions expose the directive catalog", () => {
    const diagrams = m.listDirectives().find((d) => d.name === "diagrams");
    expect(diagrams.valueKind).toBe("enum");
    expect(m.directiveValueOptions("diagrams")).toEqual(diagrams.values);
    expect(m.directiveValueOptions("title")).toBeNull();
  });

  test("validate() pins flat_map shape across `{new_song}` boundaries", () => {
    // Two `{new_song}`-separated segments each with an unclosed chord
    // produce errors from BOTH segments via
    // `flat_map(|r| r.errors)` over `result.results`. A regression
    // that collapsed this to `.next().unwrap_or_default().errors`
    // would walk only the first segment, returning 1 error here
    // instead of >= 2. Sister to lib.rs's
    // `test_validate_inner_collects_errors_across_multi_song_input`
    // (issue #2352 delta review L-1).
    const errs = m.validate("[G\n{new_song}\n[D");
    expect(Array.isArray(errs)).toBe(true);
    expect(errs.length).toBeGreaterThanOrEqual(2);
  });

  test("transpose: 0 and omitted transpose produce equal output", () => {
    // Regression guard for #1541's warning-routing ancestry: the `transpose`
    // option must be honoured even when its value is the identity. If a
    // future refactor accidentally drops the `0` branch, this test catches
    // it immediately.
    const a = m.renderText(MINIMAL);
    const b = m.renderText(MINIMAL, { transpose: 0 });
    expect(a).toBe(b);
  });

  // ---- iReal Pro conversion bindings (#2067 Phase 1) ----

  // Tiny irealb:// fixture from `crates/convert/tests/from_ireal.rs`.
  const TINY_IREAL_URL =
    "irealb://%54=%66==%41%66%72%6F=%43==%31%72%33%34%4C%62%4B%63%75%37,%37%47,%2D%20%3E%43,%44,%37%42,%2D%23%46,%47%7C,%37%44,%41%2D,%45,%2D%45%7C,%37%42,%2D%23%46,%45%2D,%7C%44%3C%34%33%54%7C%43,%44%2D%37,%7C%46,%47%37,%43%20%7C%20==%31%34%30=%33";

  test("convertChordproToIrealb returns an irealb:// URL", () => {
    const result = m.convertChordproToIrealb(MINIMAL);
    expect(typeof result.output).toBe("string");
    expect(result.output.startsWith("irealb://")).toBe(true);
    expect(Array.isArray(result.warnings)).toBe(true);
  });

  test("convertIrealbToChordproText preserves bar boundaries", () => {
    const result = m.convertIrealbToChordproText(TINY_IREAL_URL);
    expect(typeof result.output).toBe("string");
    expect(result.output.length).toBeGreaterThan(0);
    expect(result.output).toContain("|");
    expect(Array.isArray(result.warnings)).toBe(true);
  });

  test("renderTextWithWarnings reports the kind and the position of a warning", () => {
    const result = m.renderTextWithWarnings("{title: T}\n{capo: 99}\n[C]Hello");
    expect(result.warnings[0]).toMatchObject({
      kind: "invalid-capo",
      line: 2,
      column: 1,
    });
    expect(result.warnings[0].message).toContain("99");
  });

  test("convertIrealbToChordproText throws on invalid URL", () => {
    // Sister-binding parity with the Rust unit test
    // `test_convert_irealb_to_chordpro_text_invalid_url_errors`.
    expect(() => m.convertIrealbToChordproText("not a url")).toThrow();
  });

  // ---- iReal Pro SVG render (#2067 Phase 2a) ----

  test("renderIrealSvg emits an SVG document", () => {
    const svg = m.renderIrealSvg(TINY_IREAL_URL);
    expect(typeof svg).toBe("string");
    expect(svg.includes("<svg")).toBe(true);
  });

  test("renderIrealSvg throws on invalid URL", () => {
    expect(() => m.renderIrealSvg("not a url")).toThrow();
  });

  // ---- iReal Pro AST round-trip (#2067 Phase 2b) ----

  test("parseIrealb returns AST-shaped JSON", () => {
    const json = m.parseIrealb(TINY_IREAL_URL);
    expect(typeof json).toBe("string");
    const document = JSON.parse(json);
    expect(document.formatVersion).toBe(1);
    expect(document).toHaveProperty("name");
    const obj = document.songs[0];
    expect(obj).toHaveProperty("title");
    expect(obj).toHaveProperty("sections");
    expect(obj).toHaveProperty("key_signature");
    expect(obj).toHaveProperty("time_signature");
    expect(Array.isArray(obj.sections)).toBe(true);
  });

  test("parseIrealb throws on invalid URL", () => {
    expect(() => m.parseIrealb("not a url")).toThrow();
  });

  test("serializeIrealb round-trips with parseIrealb", () => {
    const json1 = m.parseIrealb(TINY_IREAL_URL);
    const url2 = m.serializeIrealb(json1);
    expect(typeof url2).toBe("string");
    expect(url2.startsWith("irealb://")).toBe(true);
    // Re-parse must produce the same AST JSON; pins the wire-format
    // stability promise documented on parseIrealb.
    const json2 = m.parseIrealb(url2);
    expect(json2).toBe(json1);
  });

  test("serializeIrealb throws on invalid JSON", () => {
    expect(() => m.serializeIrealb("{ not real json")).toThrow();
  });

  test("serializeIrealb throws on missing required fields", () => {
    // Empty object lacks every documented IrealSong field; the
    // deserializer must reject rather than fabricate defaults.
    expect(() => m.serializeIrealb("{}")).toThrow();
  });

  // ---- iReal Pro PNG / PDF render (#2067 Phase 2c) ----

  test("renderIrealPng emits a PNG byte stream", () => {
    const buf = m.renderIrealPng(TINY_IREAL_URL);
    expect(Buffer.isBuffer(buf)).toBe(true);
    expect(buf.length).toBeGreaterThan(8);
    // PNG signature: 89 50 4E 47 0D 0A 1A 0A
    expect(buf.slice(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])))
      .toBe(true);
  });

  test("renderIrealPng throws on invalid URL", () => {
    expect(() => m.renderIrealPng("not a url")).toThrow();
  });

  test("renderIrealPdf emits a PDF byte stream", () => {
    const buf = m.renderIrealPdf(TINY_IREAL_URL);
    expect(Buffer.isBuffer(buf)).toBe(true);
    expect(buf.length).toBeGreaterThan(5);
    expect(buf.slice(0, 5).toString("ascii")).toBe("%PDF-");
  });

  test("renderIrealPdf throws on invalid URL", () => {
    expect(() => m.renderIrealPdf("not a url")).toThrow();
  });

  test.each(require("../../chordpro/tests/binding-error-cases.json"))(
    "$name is rejected with code $code",
    ({ call, args, code }) => {
      expect(() => m[call](...args)).toThrow(expect.objectContaining({ code }));
    },
  );

  test.each([NaN, Infinity, -Infinity])("a transpose of %s is rejected", (transpose) => {
    expect(() => m.renderText(MINIMAL, { transpose })).toThrow(
      expect.objectContaining({ code: "InvalidArgument" }),
    );
  });

  test("undefined and null options or properties select the defaults", () => {
    const plain = m.renderText(MINIMAL);
    for (const options of [
      undefined,
      null,
      {},
      { transpose: undefined, config: undefined },
      { transpose: null, config: null },
    ]) {
      expect(m.renderText(MINIMAL, options)).toBe(plain);
    }
  });

  test("null or undefined diagram options and defines mean no defines", () => {
    const bare = m.chordDiagramSvg("C", "guitar");
    for (const options of [undefined, null, {}, { defines: null }, { defines: [] }]) {
      expect(m.chordDiagramSvg("C", "guitar", options)).toBe(bare);
    }
  });
});
