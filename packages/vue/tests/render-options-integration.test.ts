import { describe, expect, test, vi } from 'vitest';
import { effectScope } from 'vue';

import { useChordRender } from '../src/use-chord-render';

// Runs against the REAL `@chordsketch/wasm` build: the composable hands the
// renderer `{ transpose: undefined, config }`, and only the real module decides
// whether a property that is present but undefined is accepted.

describe('useChordRender given only one render option', () => {
  test.each([
    ['config', { config: 'ukulele' }],
    ['transpose', { transpose: 2 }],
  ])('renders when only %s is set', async (_name, options) => {
    const scope = effectScope();
    const render = scope.run(() =>
      useChordRender('{title: T}\n[C]Hi', { format: 'text', ...options }),
    )!;

    await vi.waitFor(() => expect(render.loading.value).toBe(false));
    expect(render.error.value).toBeNull();
    expect(render.output.value).toContain('Hi');
    scope.stop();
  });
});
