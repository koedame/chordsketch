import { render, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { ChordDiagram } from '../src/chord-diagram';

/**
 * `<ChordDiagram compact>` plumbing: a stub WASM loader records the options
 * the hook passed, so the compact request can be asserted without a real
 * WASM build.
 */
type DiagramOptions = { compact?: boolean; orientation?: string | null };

function recordingLoader(record: (options: DiagramOptions) => void) {
  return async () => ({
    default: async () => undefined,
    chordDiagramSvg: (_chord: string, _instrument: string, options: DiagramOptions = {}) => {
      record(options);
      return '<svg data-stub="diagram"></svg>';
    },
    diagramPitches: () => null,
  });
}

describe('<ChordDiagram compact>', () => {
  it('asks the renderer for the compact size', async () => {
    const calls: DiagramOptions[] = [];
    render(
      <ChordDiagram
        chord="Am"
        instrument="guitar"
        compact
        orientation="vertical"
        wasmLoader={recordingLoader((o) => calls.push(o))}
      />,
    );
    await waitFor(() => expect(calls.length).toBeGreaterThan(0));
    expect(calls[0]?.compact).toBe(true);
    expect(calls[0]?.orientation).toBe('vertical');
  });

  it('marks the wrapper with the compact modifier class', async () => {
    const { container } = render(
      <ChordDiagram chord="Am" instrument="guitar" compact wasmLoader={recordingLoader(() => {})} />,
    );
    await waitFor(() =>
      expect(container.querySelector('.chordsketch-diagram--compact')).not.toBeNull(),
    );
  });

  it('does not ask for the compact size when compact is not requested', async () => {
    const calls: DiagramOptions[] = [];
    render(
      <ChordDiagram
        chord="Am"
        instrument="guitar"
        wasmLoader={recordingLoader((o) => calls.push(o))}
      />,
    );
    await waitFor(() => expect(calls.length).toBeGreaterThan(0));
    expect(calls[0]?.compact).toBeFalsy();
  });
});
