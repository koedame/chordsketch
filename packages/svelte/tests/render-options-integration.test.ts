import { describe, expect, test, vi } from 'vitest';

import { useChordRender } from '../src/use-chord-render.svelte';
import { inEffectRoot } from './runes.svelte';

// Runs against the REAL `@chordsketch/wasm` build: the helper hands the
// renderer `{ transpose: undefined, config }`, and only the real module decides
// whether a property that is present but undefined is accepted.

describe('useChordRender given only one render option', () => {
  test.each([
    ['config', { config: 'ukulele' }],
    ['transpose', { transpose: 2 }],
  ])('renders when only %s is set', async (_name, options) => {
    const { value: render, destroy } = inEffectRoot(() =>
      useChordRender('{title: T}\n[C]Hi', { format: 'text', ...options }),
    );

    await vi.waitFor(() => expect(render.loading).toBe(false));
    expect(render.error).toBeNull();
    expect(render.output).toContain('Hi');
    destroy();
  });
});
