import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { listedNpmPackages, unlistedNpmPackages } from '../vite-license-notices';

const NOTICE = [
  '## Rust crates',
  'Used by: adler2 2.0.1',
  '',
  '## npm packages bundled into the desktop app',
  'Used by: @codemirror/view 6.42.1, react 18.3.1',
].join('\n');

describe('listedNpmPackages', () => {
  it('reads the names of the npm section and leaves the Rust crates out', () => {
    expect([...listedNpmPackages(NOTICE)].sort()).toEqual(['@codemirror/view', 'react']);
  });

  it('finds the npm section of the committed notice', () => {
    const committed = readFileSync(resolve(__dirname, '../../../THIRD_PARTY_LICENSES.md'), 'utf8');
    expect(listedNpmPackages(committed)).toContain('react');
    expect(listedNpmPackages(committed)).not.toContain('adler2');
  });
});

describe('unlistedNpmPackages', () => {
  const listed = listedNpmPackages(NOTICE);

  it('reports a bundled package that the notice does not name', () => {
    const ids = [
      '/repo/packages/react/node_modules/@codemirror/view/dist/index.js',
      '\0/repo/packages/playground/node_modules/react/index.js?commonjs-module',
      '/repo/packages/react/node_modules/left-pad/index.js',
      '/repo/packages/react/node_modules/@scope/new/index.js',
    ];
    expect(unlistedNpmPackages(ids, listed)).toEqual(['@scope/new', 'left-pad']);
  });

  it('ignores our own sources and the modules Vite generates', () => {
    const ids = [
      '/repo/packages/playground/src/chordpro/main.tsx',
      '/repo/packages/vue/node_modules/@chordsketch/wasm/web/chordsketch_wasm.js',
      '\0vite/preload-helper.js',
    ];
    expect(unlistedNpmPackages(ids, listed)).toEqual([]);
  });
});
