// Sister-site behaviour parity with `@chordsketch/react`'s
// `chord-source-edit.ts`. The helpers in `capo-edit.ts` are a
// deliberate copy (see the file header for the rationale); this
// test pins the observable behaviour so a future tweak in the
// React package fails CI here if not propagated.

import test from 'node:test';
import assert from 'node:assert/strict';

import {
  CAPO_MAX,
  CAPO_MIN,
  changedLines,
  readCapo,
  setCapoInSource,
} from './capo-edit.ts';

test('CAPO_MIN / CAPO_MAX match the playground toolbar range', () => {
  assert.equal(CAPO_MIN, 0);
  assert.equal(CAPO_MAX, 12);
});

test('readCapo returns 0 for missing / negative / non-numeric directive', () => {
  assert.equal(readCapo(''), 0);
  assert.equal(readCapo('{title: Demo}\n[C]Hello'), 0);
  assert.equal(readCapo('{capo: -3}\n[C]Hello'), 0);
  assert.equal(readCapo('{capo: }\n[C]Hello'), 0);
});

test('readCapo parses + clamps positive values into [0, 12]', () => {
  assert.equal(readCapo('{capo: 5}\nlyrics'), 5);
  assert.equal(readCapo('{capo: 99}\nlyrics'), CAPO_MAX);
});

test('setCapoInSource updates an existing directive in place', () => {
  assert.equal(
    setCapoInSource('{title: Demo}\n{capo: 2}\n[C]Hello', 5),
    '{title: Demo}\n{capo: 5}\n[C]Hello',
  );
});

test('setCapoInSource(0) removes the directive (including trailing newline)', () => {
  assert.equal(
    setCapoInSource('{title: Demo}\n{capo: 2}\n[C]Hello', 0),
    '{title: Demo}\n[C]Hello',
  );
});

test('setCapoInSource inserts after the metadata anchor when no directive exists', () => {
  assert.equal(
    setCapoInSource('{title: Demo}\n{key: G}\n[C]Hello', 4),
    '{title: Demo}\n{key: G}\n{capo: 4}\n[C]Hello',
  );
});

test('setCapoInSource inserts at start when no anchor exists', () => {
  assert.equal(setCapoInSource('[C]Hello', 3), '{capo: 3}\n[C]Hello');
});

test('setCapoInSource clamps capo into [CAPO_MIN, CAPO_MAX] before writing', () => {
  assert.equal(setCapoInSource('[C]Hi', 99), '{capo: 12}\n[C]Hi');
  assert.equal(setCapoInSource('[C]Hi', -5), '[C]Hi');
});

test('round-trip: setCapoInSource then readCapo returns the input', () => {
  const source = '{title: Demo}\n{key: D}\n[C]Hello';
  for (const value of [0, 1, 5, 7, 12]) {
    assert.equal(readCapo(setCapoInSource(source, value)), value);
  }
});

test('setCapoInSource rewrites every spelling instead of adding a second line', () => {
  for (const line of ['{CAPO: 2}', '{capo 2}', '{meta: capo 2}', '{meta capo 2}']) {
    assert.equal(readCapo(`${line}\n[C]Hi`), 2, line);
    assert.equal(setCapoInSource(`${line}\n[C]Hi`, 3), '{capo: 3}\n[C]Hi', line);
  }
});

test('setCapoInSource keeps the selector and leaves other instruments alone', () => {
  const source = '{capo: 1}\n{capo-guitar: 2}\n{capo-piano: 3}\n[C]Hi';
  assert.equal(readCapo(source), 2);
  assert.equal(
    setCapoInSource(source, 5),
    '{capo: 1}\n{capo-guitar: 5}\n{capo-piano: 3}\n[C]Hi',
  );
  assert.equal(setCapoInSource(source, 0), '{capo-piano: 3}\n[C]Hi');
});

test('the capo that applies is read and rewritten, as the preview renders it', () => {
  const cases: [string, number, string, string][] = [
    [
      '{+config.instrument.type: piano}\n{capo: 1}\n{capo-piano: 3}\n[C]a',
      3,
      '{+config.instrument.type: piano}\n{capo: 1}\n{capo-piano: 7}\n[C]a',
      '{+config.instrument.type: piano}\n[C]a',
    ],
    [
      '{capo: 1}\n{start_of_verse-piano}\n{capo: 5}\n{end_of_verse}\n[C]a',
      1,
      '{capo: 7}\n{start_of_verse-piano}\n{capo: 5}\n{end_of_verse}\n[C]a',
      '{start_of_verse-piano}\n{capo: 5}\n{end_of_verse}\n[C]a',
    ],
    [
      '{title: x}\n{capo: 1}\n{capo-title: 4}\n[C]a',
      4,
      '{title: x}\n{capo: 1}\n{capo-title: 7}\n[C]a',
      '{title: x}\n[C]a',
    ],
  ];
  for (const [source, read, rewritten, removed] of cases) {
    assert.equal(readCapo(source), read, source);
    assert.equal(setCapoInSource(source, 7), rewritten);
    assert.equal(setCapoInSource(source, 0), removed);
  }
});

test('setCapoInSource keeps blank lines and indentation below the directive', () => {
  assert.equal(setCapoInSource('{capo: 2}\n\n\n  [D]Hi', 3), '{capo: 3}\n\n\n  [D]Hi');
});

test('the last {capo} takes effect, and 0 removes all of that song', () => {
  assert.equal(readCapo('{capo: 2}\n{capo: 7}'), 7);
  assert.equal(setCapoInSource('{capo: 1}\n{capo: 2}\n[C]x', 0), '[C]x');
  assert.equal(setCapoInSource('{capo: 1}\n{ns}\n{capo: 2}', 0), '{capo: 1}\n{ns}');
});

test('setCapoInSource leaves commented and verbatim {capo} text alone', () => {
  const source = '# {capo: 2}\n{sot}\n{capo: 3}\n{eot}';
  assert.equal(readCapo(source), 0);
  assert.equal(setCapoInSource(source, 5), `{capo: 5}\n${source}`);
});

test('a tab left open in one song does not hide the capo of the next', () => {
  assert.equal(readCapo('{sot}\n{new_song}\n{capo: 2}'), 2);
});

test('changedLines covers only the lines that differ', () => {
  const cases: [string, number, string][] = [
    ['{title: a}\r\n{capo: 2}\r\n{key: G}\r\n', 3, '{capo: 3}\r\n'],
    ['{title: a}\n{capo: 2}\n{key: G}\n', 0, ''],
    ['{title: a}\n[C]x', 3, '{capo: 3}\n'],
  ];
  for (const [before, capo, text] of cases) {
    const after = setCapoInSource(before, capo);
    const change = changedLines(before, after);
    assert.equal(change.text, text);
    assert.equal(before.slice(0, change.start) + change.text + before.slice(change.end), after);
  }
});
