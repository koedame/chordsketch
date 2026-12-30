import {
  ref,
  toValue,
  watchEffect,
  type MaybeRefOrGetter,
  type Ref,
} from 'vue';

import { defaultWasmLoader, loadWasm } from './wasm-loader';

// Narrow WASM surface this composable touches. Kept structural so
// the Vue package does not drag the WASM glue into its type graph —
// the module is dynamically imported at runtime.
interface DiagramRenderer {
  /**
   * Browser-build init function. Optional because the Node build
   * has none — see `wasm-loader.ts`, which owns the call.
   */
  default?: unknown;
  /**
   * Returns the SVG for the given chord+instrument pair, or
   * `null` / `undefined` when there is no voicing. Returning `null`
   * (rather than throwing) lets hosts render a "chord not found"
   * fallback without try/catch.
   *
   * Throws when `instrument` is not one of the supported values
   * (`"guitar"`, `"ukulele"`, `"charango"`, `"piano"` + aliases).
   */
  chordDiagramSvg: (
    chord: string,
    instrument: string,
    options?: {
      defines?: ChordDefine[];
      orientation?: ChordDiagramOrientation | null;
      compact?: boolean;
    },
  ) => string | null | undefined;
}

/** A `{define}` voicing: the chord name and the body of the directive. */
export interface ChordDefine {
  name: string;
  raw: string;
}

/** Diagram orientation accepted by {@link useChordDiagram}. */
export type ChordDiagramOrientation = 'vertical' | 'horizontal';

/**
 * Mirror of the Rust-side `MAX_RESOLVER_INPUT_LEN` (64 bytes) — see
 * `crates/chordpro/src/chord_diagram.rs`. The wasm boundary applies
 * the same cap inside `resolve_orientation`, so this JS-side check
 * is defense-in-depth: it clears wildly oversized strings before
 * they cross the wasm ABI. The `ChordDiagramOrientation` type
 * already constrains TS callers to the two short literals; this
 * guard catches hostile direct callers that cast around the type.
 */
const MAX_ORIENTATION_INPUT_LEN = 64;

/** Supported instrument families for chord diagram lookup. */
export type ChordDiagramInstrument =
  | 'guitar'
  | 'ukulele'
  | 'uke'
  | 'charango'
  | 'piano'
  | 'keyboard'
  | 'keys';

/** Options accepted by {@link useChordDiagram}. */
export interface UseChordDiagramOptions {
  /** Instrument family. Defaults to `"guitar"`. */
  instrument?: ChordDiagramInstrument;
  /**
   * Song-level `{define: <name> <raw>}` voicings consulted before
   * the built-in voicing database.
   */
  defines?: ReadonlyArray<ChordDefine>;
  /** Diagram orientation. Defaults to the renderer's vertical layout. */
  orientation?: ChordDiagramOrientation;
  /** Render the compact above-a-lyric layout. Defaults to `false`. */
  compact?: boolean;
}

/** State exposed by {@link useChordDiagram}. */
export interface ChordDiagramResult {
  /**
   * Inline SVG string, or `null` when the voicing database has no
   * entry for this (chord, instrument) pair. Consumers typically
   * render a "chord not found" fallback when this is `null`.
   */
  svg: Ref<string | null>;
  /** `true` while the WASM module loads or a lookup is in flight. */
  loading: Ref<boolean>;
  /**
   * Set when the instrument is rejected by the underlying renderer
   * or when WASM init fails. Unknown chords are NOT errors — they
   * surface via `svg.value === null`.
   */
  error: Ref<Error | null>;
}

/**
 * WASM loader injected by tests. Production callers take the
 * default, which lazy-loads `@chordsketch/wasm`.
 *
 * @internal
 */
export type ChordDiagramWasmLoader = () => Promise<DiagramRenderer>;

/**
 * Look up an SVG chord diagram for `(chord, instrument)` via
 * `@chordsketch/wasm`. The WASM module is loaded lazily and cached
 * per composable instance; the lookup re-runs whenever one of the
 * reactive inputs changes.
 *
 * ```ts
 * const { svg, loading, error } = useChordDiagram('Am', { instrument: 'guitar' });
 * ```
 */
export function useChordDiagram(
  chord: MaybeRefOrGetter<string>,
  options: MaybeRefOrGetter<UseChordDiagramOptions> = {},
  loader: ChordDiagramWasmLoader = defaultWasmLoader,
): ChordDiagramResult {
  const svg = ref<string | null>(null);
  const loading = ref(true);
  const error = ref<Error | null>(null);

  watchEffect((onCleanup) => {
    // Read every reactive input before the first await — see the
    // same note in `use-chord-render.ts`.
    const name = toValue(chord);
    const {
      instrument = 'guitar',
      defines,
      orientation,
      compact,
    } = toValue(options);
    const definesArray = defines?.map(({ name, raw }) => ({ name, raw }));

    let cancelled = false;
    onCleanup(() => {
      cancelled = true;
    });

    const run = async (): Promise<void> => {
      loading.value = true;
      try {
        const renderer = await loadWasm(loader);
        if (cancelled) return;
        // Clear oversized orientation strings before crossing the
        // wasm ABI — see `MAX_ORIENTATION_INPUT_LEN`.
        const safeOrientation =
          typeof orientation === 'string' && orientation.length > MAX_ORIENTATION_INPUT_LEN
            ? null
            : (orientation ?? null);

        const result = renderer.chordDiagramSvg(name, instrument, {
          defines: definesArray,
          orientation: safeOrientation,
          compact,
        });
        if (cancelled) return;
        svg.value = result ?? null;
        error.value = null;
      } catch (e) {
        if (cancelled) return;
        error.value = e instanceof Error ? e : new Error(String(e));
        // Clear the previous SVG so a bad instrument does not keep
        // showing the previous chord's diagram — unlike
        // `<ChordSheet>`, diagrams are tiny / per-chord, and
        // keeping a stale image alongside an instrument-mismatch
        // error would be visually confusing.
        svg.value = null;
      } finally {
        if (!cancelled) {
          loading.value = false;
        }
      }
    };

    void run();
  });

  return { svg, loading, error };
}
