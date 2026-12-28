import XCTest
import ChordSketch

final class ChordSketchTests: XCTestCase {
    let minimalInput = "{title: Test}\n[C]Hello"
    // Tiny irealb:// fixture from `crates/convert/tests/from_ireal.rs`.
    let tinyIrealUrl = "irealb://%54=%66==%41%66%72%6F=%43==%31%72%33%34%4C%62%4B%63%75%37,%37%47,%2D%20%3E%43,%44,%37%42,%2D%23%46,%47%7C,%37%44,%41%2D,%45,%2D%45%7C,%37%42,%2D%23%46,%45%2D,%7C%44%3C%34%33%54%7C%43,%44%2D%37,%7C%46,%47%37,%43%20%7C%20==%31%34%30=%33"

    func testVersion() throws {
        let v = ChordSketch.version()
        XCTAssertFalse(v.isEmpty)
    }

    func testRenderText() throws {
        let text = try ChordSketch.renderText(input: minimalInput)
        XCTAssert(text.contains("Test"))
        XCTAssert(text.contains("Hello"))
    }

    func testRenderHtml() throws {
        let html = try ChordSketch.renderHtml(input: minimalInput)
        XCTAssert(html.contains("Test"))
    }

    func testRenderPdf() throws {
        let pdf = try ChordSketch.renderPdf(input: minimalInput)
        XCTAssertFalse(pdf.isEmpty)
        // PDF files start with %PDF
        XCTAssertEqual(String(bytes: Array(pdf.prefix(4)), encoding: .ascii), "%PDF")
    }

    func testValidate() throws {
        let errors = ChordSketch.validate(input: minimalInput)
        XCTAssert(errors.isEmpty)
    }

    func testRenderWithPreset() throws {
        let text = try ChordSketch.renderText(input: minimalInput, options: RenderOptions(config: "guitar"))
        XCTAssert(text.contains("Test"))
    }

    func testRenderWithTranspose() throws {
        let text = try ChordSketch.renderText(input: minimalInput, options: RenderOptions(transpose: 2))
        XCTAssertFalse(text.isEmpty)
    }

    func testChordDiagramOptions() throws {
        let svg = try ChordSketch.chordDiagramSvg(
            chord: "Am", instrument: "guitar", options: ChordDiagramOptions(compact: true))
        XCTAssertTrue(svg?.contains("<svg") ?? false)
    }

    func testParseChordpro() throws {
        let json = try ChordSketch.parseChordpro(input: minimalInput)
        XCTAssertTrue(json.hasPrefix("{"))
    }

    func testParseChordproKeepsEverySong() throws {
        let json = try ChordSketch.parseChordpro(input: "{title: One}\n{new_song}\n{title: Two}")
        XCTAssertTrue(json.hasPrefix("{\"formatVersion\":1,\"songs\":["), "unexpected document: \(json.prefix(200))")
        XCTAssertTrue(json.contains("\"title\":\"One\""))
        XCTAssertTrue(json.contains("\"title\":\"Two\""))
    }

    // iReal Pro conversion (#2067 Phase 1).

    func testConvertChordproToIrealb() throws {
        let result = try ChordSketch.convertChordproToIrealb(input: minimalInput)
        XCTAssertTrue(result.output.hasPrefix("irealb://"), "unexpected output: \(result.output)")
    }

    func testConvertIrealbToChordproText() throws {
        let result = try ChordSketch.convertIrealbToChordproText(input: tinyIrealUrl)
        XCTAssertTrue(result.output.contains("|"), "expected barlines in output: \(result.output)")
    }

    // iReal Pro SVG render (#2067 Phase 2a).

    func testRenderIrealSvg() throws {
        let svg = try ChordSketch.renderIrealSvg(input: tinyIrealUrl)
        XCTAssertTrue(
            svg.contains("<svg"),
            "expected SVG document, got: \(svg.prefix(200))"
        )
    }

    // iReal Pro AST round-trip (#2067 Phase 2b).

    func testParseIrealbEmitsAstJson() throws {
        let json = try ChordSketch.parseIrealb(input: tinyIrealUrl)
        XCTAssertTrue(json.hasPrefix("{"), "expected JSON object, got: \(json.prefix(200))")
        XCTAssertTrue(json.contains("\"sections\""))
        XCTAssertTrue(json.contains("\"key_signature\""))
    }

    func testSerializeIrealbRoundTrip() throws {
        let json1 = try ChordSketch.parseIrealb(input: tinyIrealUrl)
        let url2 = try ChordSketch.serializeIrealb(input: json1)
        XCTAssertTrue(url2.hasPrefix("irealb://"), "unexpected output: \(url2)")
        let json2 = try ChordSketch.parseIrealb(input: url2)
        XCTAssertEqual(json1, json2,
            "AST JSON must be stable across a parse → serialize → parse round-trip")
    }

    // iReal Pro PNG / PDF render (#2067 Phase 2c).

    func testRenderIrealPng() throws {
        let png = try ChordSketch.renderIrealPng(input: tinyIrealUrl)
        XCTAssertGreaterThanOrEqual(png.count, 8)
        // PNG signature: 89 50 4E 47 0D 0A 1A 0A
        XCTAssertEqual(Array(png.prefix(8)),
                       [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
                       "expected PNG signature, got: \(Array(png.prefix(8)))")
    }

    func testRenderIrealPdf() throws {
        let pdf = try ChordSketch.renderIrealPdf(input: tinyIrealUrl)
        XCTAssertGreaterThanOrEqual(pdf.count, 5)
        XCTAssertEqual(String(bytes: Array(pdf.prefix(5)), encoding: .ascii), "%PDF-")
    }
}
