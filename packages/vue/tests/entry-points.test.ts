// @vitest-environment node
// Pure logic / source-text checks: no DOM is touched, so skip the DOM environment.
import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, test } from 'vitest';

import * as root from '../src/index';
import * as pdf from '../src/pdf';

const SRC_DIR = resolve(dirname(fileURLToPath(import.meta.url)), '../src');
const SPECIFIER = /(?:\bfrom\s+|\bimport\s*\(\s*|\bimport\s+)['"]([^'"]+)['"]/g;

/** Every module specifier reachable from `entry` through relative imports. */
function specifiersFrom(entry: string): Set<string> {
  const found = new Set<string>();
  const seen = new Set<string>();
  const visit = (file: string): void => {
    if (seen.has(file)) return;
    seen.add(file);
    for (const [, specifier] of readFileSync(file, 'utf8').matchAll(SPECIFIER)) {
      found.add(specifier);
      if (!specifier.startsWith('.')) continue;
      const base = resolve(dirname(file), specifier);
      const next = [base, `${base}.ts`].find((path) => existsSync(path) && !path.endsWith('.json'));
      if (next !== undefined) visit(next);
    }
  };
  visit(resolve(SRC_DIR, entry));
  return found;
}

describe('the ./pdf entry point', () => {
  test('carries the PDF export surface, which the root entry does not', () => {
    for (const name of ['PdfExport', 'PDF_EXPORT_DEFAULT_LABEL', 'usePdfExport']) {
      expect(pdf, name).toHaveProperty(name);
      expect(root, name).not.toHaveProperty(name);
    }
  });

  test('is the only entry whose imports reach the optional wasm-export peer', () => {
    expect(specifiersFrom('pdf.ts')).toContain('@chordsketch/wasm-export');
    expect(specifiersFrom('index.ts')).not.toContain('@chordsketch/wasm-export');
  });
});

describe('transpose limits', () => {
  test('exports the same four constants as the React and Svelte packages', () => {
    expect(root.TRANSPOSE_MIN).toBe(-11);
    expect(root.TRANSPOSE_MAX).toBe(11);
    expect(root.TRANSPOSE_DEFAULT_MIN).toBe(-6);
    expect(root.TRANSPOSE_DEFAULT_MAX).toBe(6);
  });
});
