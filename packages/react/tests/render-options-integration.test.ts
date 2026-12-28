import { renderHook, waitFor } from '@testing-library/react';
import { describe, expect, test } from 'vitest';

import { useChordRender } from '../src/use-chord-render';

// Runs against the REAL `@chordsketch/wasm` build: the hook hands the renderer
// `{ transpose: undefined, config }`, and only the real module decides whether
// a property that is present but undefined is accepted.

describe('useChordRender given only one render option', () => {
  test.each([
    ['config', { config: 'ukulele' }],
    ['transpose', { transpose: 2 }],
  ])('renders when only %s is set', async (_name, options) => {
    const { result } = renderHook(() => useChordRender('{title: T}\n[C]Hi', { format: 'text', ...options }));

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.error).toBeNull();
    expect(result.current.output).toContain('Hi');
  });
});
