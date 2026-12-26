import { render } from '@testing-library/react';
import { describe, expect, test } from 'vitest';
import { parseChordproWithOptions } from '@chordsketch/wasm';

import type { ChordproSong } from '../src/chordpro-ast';
import { renderChordproAst } from '../src/chordpro-jsx';

function renderSource(source: string, transpose = 0) {
  const json = parseChordproWithOptions(source, { transpose });
  const ast = JSON.parse(json) as ChordproSong;
  return render(renderChordproAst(ast, { chordDiagrams: { instrument: 'guitar' } })).container;
}

function texts(container: HTMLElement, selector: string): string[] {
  return Array.from(container.querySelectorAll(selector), (node) => node.textContent ?? '');
}

describe('renderChordproAst on a parsed source', () => {
  test('moves grid chords with the transposition and typesets their accidentals', () => {
    const container = renderSource(
      '{start_of_grid}\n| Bb . [Eb] . | [*Coda] . C . |\n{end_of_grid}',
      2,
    );

    expect(texts(container, '.grid-chord')).toEqual(['C', 'F', 'Coda', 'D']);
  });

  test('shows an annotation as written, without the asterisk and without a diagram', () => {
    const container = renderSource('{diagrams}\n[C]one [*Abridged]two', 2);

    expect(texts(container, '.line .chord')).toEqual(['D', 'Abridged']);
    expect(container.querySelectorAll('.chord-diagrams .chord-diagram-container')).toHaveLength(1);
  });

  test('shows the label attribute, not the attribute text, in section headings', () => {
    const container = renderSource(
      [
        '{start_of_verse: label="V 1"}',
        'one',
        '{end_of_verse}',
        '{start_of_chorus label="Refrain"}',
        'two',
        '{end_of_chorus}',
        '{chorus: label="Again"}',
      ].join('\n'),
    );

    expect(texts(container, '.section-label')).toEqual(['V 1', 'Refrain', 'Again']);
  });

  test.each([
    ["label='V 2' flush=center", 'V 2'],
    ['LABEL = Bridge', 'Bridge'],
    ['flush="center"', 'Verse'],
    ['x = 1', 'x = 1'],
    ['label="open', 'label="open'],
    ['label="a"b', 'label="a"b'],
    ['Intro = slow build', 'Intro = slow build'],
  ])('heads a verse started with %s as %s', (value, heading) => {
    const container = renderSource(`{start_of_verse: ${value}}\none\n{end_of_verse}`);

    expect(texts(container, '.section-label')).toEqual([heading]);
  });
});
