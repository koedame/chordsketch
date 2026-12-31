import { describe, expect, test } from 'vitest';

import { parseIrealSectionLabel } from '../src/ireal-bar-grid-section-prompt';

describe('parseIrealSectionLabel', () => {
  test('normalises a single A–Z letter to an uppercase letter label', () => {
    expect(parseIrealSectionLabel('a')).toEqual({ kind: 'letter', value: 'A' });
    expect(parseIrealSectionLabel(' G ')).toEqual({ kind: 'letter', value: 'G' });
  });

  test('maps the named variants case-insensitively', () => {
    expect(parseIrealSectionLabel('VERSE')).toEqual({ kind: 'verse' });
    expect(parseIrealSectionLabel('Intro')).toEqual({ kind: 'intro' });
  });

  test('gives the label that is left after a round trip through a URL', async () => {
    const wasm = await import('@chordsketch/wasm');
    if (typeof wasm.default === 'function') await wasm.default();
    const song = JSON.parse(wasm.parseIrealb('irealb://T=C==S=C==1r34LbKcu7[*AC|Z==0=0'));
    for (const typed of ['Chorus', 'Outro', 'bridge', 'Vamp', 'interlude', 'Ωmega', '🎸x', '7', 'ß']) {
      const label = parseIrealSectionLabel(typed);
      song.songs[0].sections[0].label = label;
      const read = JSON.parse(wasm.parseIrealb(wasm.serializeIrealb(JSON.stringify(song))));
      expect(read.songs[0].sections[0].label, typed).toEqual(label);
    }
  });

  test('treats a one-character label that is not A–Z as custom text', () => {
    // A letter label is always a single A–Z character. `ß` upper-cases to
    // two characters, so it must not become the two-letter label "SS".
    expect(parseIrealSectionLabel('ß')).toEqual({ kind: 'custom', value: 'ß' });
    expect(parseIrealSectionLabel('é')).toEqual({ kind: 'custom', value: 'é' });
    expect(parseIrealSectionLabel('7')).toEqual({ kind: 'custom', value: '7' });
  });
});
