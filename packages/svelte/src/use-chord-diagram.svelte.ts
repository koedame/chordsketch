import { toValue, type MaybeGetter } from './reactive';
import { defaultWasmLoader, loadWasm } from './wasm-loader';

// Narrow WASM surface this helper touches. Kept structural so the
// Svelte package does not drag the WASM glue into its type graph —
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

/** Reactive state exposed by {@link useChordDiagram}. */
export interface ChordDiagramResult {
  /**
   * Inline SVG string, or `null` when the voicing database has no
   * entry for this (chord, instrument) pair. Consumers typically
   * render a "chord not found" fallback when this is `null`.
   */
  readonly svg: string | null;
  /** `true` while the WASM module loads or a lookup is in flight. */
  readonly loading: boolean;
  /**
   * Set when the instrument is rejected by the underlying renderer
   * or when WASM init fails. Unknown chords are NOT errors — they
   * surface via `svg === null`.
   */
  readonly error: Error | null;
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
 * per loader; the lookup re-runs whenever one of the reactive
 * inputs changes.
 *
 * Call it during component initialisation — the lookup is an
 * `$effect`.
 *
 * ```ts
 * const diagram = useChordDiagram(() => chord, () => ({ instrument: 'guitar' }));
 * ```
 */
export function useChordDiagram(
  chord: MaybeGetter<string>,
  options: MaybeGetter<UseChordDiagramOptions> = {},
  loader: ChordDiagramWasmLoader = defaultWasmLoader,
): ChordDiagramResult {
  let svg = $state<string | null>(null);
  let loading = $state(true);
  let error = $state<Error | null>(null);

  $effect(() => {
    // Read every reactive input before the first await — see the
    // same note in `use-chord-render.svelte.ts`.
    const name = toValue(chord);
    const { instrument = 'guitar', defines, orientation, compact } = toValue(options);
    const definesArray = defines?.map(({ name, raw }) => ({ name, raw }));

    let cancelled = false;

    const run = async (): Promise<void> => {
      loading = true;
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
        svg = result ?? null;
        error = null;
      } catch (e) {
        if (cancelled) return;
        error = e instanceof Error ? e : new Error(String(e));
        // Clear the previous SVG so a bad instrument does not keep
        // showing the previous chord's diagram — unlike
        // `<ChordSheet>`, diagrams are tiny / per-chord, and
        // keeping a stale image alongside an instrument-mismatch
        // error would be visually confusing.
        svg = null;
      } finally {
        if (!cancelled) {
          loading = false;
        }
      }
    };

    void run();

    return () => {
      cancelled = true;
    };
  });

  return {
    get svg() {
      return svg;
    },
    get loading() {
      return loading;
    },
    get error() {
      return error;
    },
  };
}
