import { render } from '@testing-library/react';
import { describe, expect, test } from 'vitest';
import { parseChordpro } from '@chordsketch/wasm';

import type { ChordproDocument } from '../src/chordpro-ast';
import { renderChordproAst } from '../src/chordpro-jsx';

function renderSource(source: string, transpose = 0) {
  const json = parseChordpro(source, { transpose });
  const ast = JSON.parse(json) as ChordproDocument;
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

describe('renderChordproAst on a source with two songs', () => {
  const source = [
    '{title: First}',
    '{diagrams}',
    '[C]one',
    '{new_song}',
    '{title: Second}',
    '{diagrams}',
    '{start_of_chorus}',
    '[G]two',
    '{end_of_chorus}',
    '{chorus}',
  ].join('\n');

  test('renders every song in order with a separator between them', () => {
    const container = renderSource(source);

    expect(Array.from(container.children, (node) => `${node.tagName}.${node.classList[0]}`)).toEqual(
      ['ARTICLE.song', 'HR.song-separator', 'ARTICLE.song'],
    );
    expect(texts(container, 'h1')).toEqual(['First', 'Second']);
  });

  test('tags the lines of a later song with their line in the whole source', () => {
    const container = renderSource(source);
    const second = container.querySelectorAll('.song')[1];

    expect(second.querySelector('h1')?.getAttribute('data-source-line')).toBe('5');
    expect(second.querySelector('.line')?.getAttribute('data-source-line')).toBe('8');
  });

  test('gives each diagram grid its own heading id', () => {
    const container = renderSource(source);
    const sections = Array.from(container.querySelectorAll('.chord-diagrams'));

    const ids = sections.map((section) => section.getAttribute('aria-labelledby'));
    expect(new Set(ids).size).toBe(2);
    for (const section of sections) {
      expect(section.querySelector('h3')?.id).toBe(section.getAttribute('aria-labelledby'));
    }
  });
});
