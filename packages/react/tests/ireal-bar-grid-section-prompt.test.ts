import { describe, expect, test } from 'vitest';

import { parseIrealSectionLabel } from '../src/ireal-bar-grid-section-prompt';

describe('parseIrealSectionLabel', () => {
  test('normalises a single A–Z letter to an uppercase letter label', () => {
    expect(parseIrealSectionLabel('a')).toEqual({ kind: 'letter', value: 'A' });
    expect(parseIrealSectionLabel(' G ')).toEqual({ kind: 'letter', value: 'G' });
  });

  test('maps the named variants case-insensitively and keeps other text custom', () => {
    expect(parseIrealSectionLabel('VERSE')).toEqual({ kind: 'verse' });
    expect(parseIrealSectionLabel('Intro')).toEqual({ kind: 'intro' });
    for (const value of ['Chorus', 'Outro', 'Bridge']) {
      expect(parseIrealSectionLabel(value)).toEqual({ kind: 'custom', value });
    }
    expect(parseIrealSectionLabel('Head arrangement')).toEqual({
      kind: 'custom',
      value: 'Head arrangement',
    });
  });

  test('treats a one-character label that is not A–Z as custom text', () => {
    // A letter label is always a single A–Z character. `ß` upper-cases to
    // two characters, so it must not become the two-letter label "SS".
    expect(parseIrealSectionLabel('ß')).toEqual({ kind: 'custom', value: 'ß' });
    expect(parseIrealSectionLabel('é')).toEqual({ kind: 'custom', value: 'é' });
    expect(parseIrealSectionLabel('7')).toEqual({ kind: 'custom', value: '7' });
  });
});
