/**
 * Unit tests for pure utility functions in command-utils.ts.
 *
 * Run with:
 *   node --experimental-transform-types --test src/command-utils.test.ts
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  extensionForFormat,
  isWasmRenderModule,
  skippedLinesMessage,
  defaultExportPath,
  FORMAT_HTML,
  FORMAT_TEXT,
  FORMAT_PDF,
} from './command-utils.ts';

// ── extensionForFormat ────────────────────────────────────────────────────────

test('extensionForFormat: HTML maps to .html', () => {
  assert.equal(extensionForFormat(FORMAT_HTML), '.html');
});

test('extensionForFormat: Plain text maps to .txt', () => {
  assert.equal(extensionForFormat(FORMAT_TEXT), '.txt');
});

test('extensionForFormat: PDF maps to .pdf', () => {
  assert.equal(extensionForFormat(FORMAT_PDF), '.pdf');
});

// ── isWasmRenderModule ────────────────────────────────────────────────────────

test('isWasmRenderModule: accepts object with all three render functions', () => {
  const mod = {
    renderHtmlWithWarningsAndOptions: () => ({ output: '', warnings: [] }),
    renderTextWithWarningsAndOptions: () => ({ output: '', warnings: [] }),
    renderPdfWithWarningsAndOptions: () => ({ output: new Uint8Array(0), warnings: [] }),
  };
  assert.ok(isWasmRenderModule(mod));
});

test('isWasmRenderModule: rejects null', () => {
  assert.equal(isWasmRenderModule(null), false);
});

test('isWasmRenderModule: rejects non-object (string)', () => {
  assert.equal(isWasmRenderModule('module'), false);
});

test('isWasmRenderModule: rejects non-object (number)', () => {
  assert.equal(isWasmRenderModule(42), false);
});

test('isWasmRenderModule: rejects object missing renderHtmlWithWarningsAndOptions', () => {
  const mod = { renderTextWithWarningsAndOptions: () => '', renderPdfWithWarningsAndOptions: () => new Uint8Array(0) };
  assert.equal(isWasmRenderModule(mod), false);
});

test('isWasmRenderModule: rejects object missing renderTextWithWarningsAndOptions', () => {
  const mod = { renderHtmlWithWarningsAndOptions: () => '', renderPdfWithWarningsAndOptions: () => new Uint8Array(0) };
  assert.equal(isWasmRenderModule(mod), false);
});

test('isWasmRenderModule: rejects object missing renderPdfWithWarningsAndOptions', () => {
  const mod = { renderHtmlWithWarningsAndOptions: () => '', renderTextWithWarningsAndOptions: () => '' };
  assert.equal(isWasmRenderModule(mod), false);
});

test('isWasmRenderModule: rejects object where renderHtmlWithWarningsAndOptions is not a function', () => {
  const mod = { renderHtmlWithWarningsAndOptions: 'not a function', renderTextWithWarningsAndOptions: () => '', renderPdfWithWarningsAndOptions: () => new Uint8Array(0) };
  assert.equal(isWasmRenderModule(mod), false);
});

test('isWasmRenderModule: rejects empty object', () => {
  assert.equal(isWasmRenderModule({}), false);
});

test('isWasmRenderModule: rejects undefined', () => {
  assert.equal(isWasmRenderModule(undefined), false);
});

test('isWasmRenderModule: rejects object where renderTextWithWarningsAndOptions is not a function', () => {
  const mod = { renderHtmlWithWarningsAndOptions: () => '', renderTextWithWarningsAndOptions: 42, renderPdfWithWarningsAndOptions: () => new Uint8Array(0) };
  assert.equal(isWasmRenderModule(mod), false);
});

test('isWasmRenderModule: rejects object where renderTextWithWarningsAndOptions is undefined', () => {
  // undefined is the most common real-world case: a partially-initialised module
  // that exports renderHtmlWithWarningsAndOptions and renderPdfWithWarningsAndOptions but not renderTextWithWarningsAndOptions.
  const mod = { renderHtmlWithWarningsAndOptions: () => '', renderTextWithWarningsAndOptions: undefined, renderPdfWithWarningsAndOptions: () => new Uint8Array(0) };
  assert.equal(isWasmRenderModule(mod), false);
});

test('isWasmRenderModule: rejects object where renderPdfWithWarningsAndOptions is not a function (null)', () => {
  // `typeof null === "object"` is truthy, so null bypasses the early non-object
  // guard and must be caught by the per-property typeof check.
  const mod = { renderHtmlWithWarningsAndOptions: () => '', renderTextWithWarningsAndOptions: () => '', renderPdfWithWarningsAndOptions: null };
  assert.equal(isWasmRenderModule(mod), false);
});

// ── defaultExportPath ─────────────────────────────────────────────────────────

test('defaultExportPath: replaces .cho with .html', () => {
  const result = defaultExportPath('/home/user/song.cho', '.html');
  assert.equal(result, '/home/user/song.html');
});

test('defaultExportPath: replaces .chordpro with .pdf', () => {
  const result = defaultExportPath('/songs/track.chordpro', '.pdf');
  assert.equal(result, '/songs/track.pdf');
});

test('defaultExportPath: appends extension when source has no extension', () => {
  const result = defaultExportPath('/home/user/mysong', '.html');
  assert.equal(result, '/home/user/mysong.html');
});

test('defaultExportPath: appends extension to hidden file (dotfile, no ext)', () => {
  // path.extname('.chordpro') returns '' so the stem is '.chordpro'
  const result = defaultExportPath('/home/user/.chordpro', '.html');
  assert.equal(result, '/home/user/.chordpro.html');
});

test('defaultExportPath: preserves directory', () => {
  const result = defaultExportPath('/a/b/c/song.cho', '.txt');
  assert.equal(result, '/a/b/c/song.txt');
});

// ── skippedLinesMessage ───────────────────────────────────────────────────────

test('skippedLinesMessage: stays quiet when every line was read', () => {
  assert.equal(skippedLinesMessage([{ kind: 'missing-glyph', message: 'm' }]), undefined);
});

test('skippedLinesMessage: counts the lines that could not be read', () => {
  const warning = { kind: 'parse-error', message: 'm', line: 3, column: 9 };
  assert.match(skippedLinesMessage([warning]) ?? '', /1 line could not be read and is missing/);
  assert.match(
    skippedLinesMessage([warning, warning]) ?? '',
    /2 lines could not be read and are missing/,
  );
});
