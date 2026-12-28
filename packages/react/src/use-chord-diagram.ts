import { useEffect, useRef, useState } from 'react';

import { initWasm } from './wasm-init';

// Narrow WASM surface this hook touches. Kept structural so the
// React package does not drag the WASM glue into its type graph —
// the module is dynamically imported at runtime. Keep in sync with
// `tests/helpers/*` stubs that simulate this module.
interface DiagramRenderer {
  /** Browser-build init; absent on the Node build (`initWasm` copes with both). */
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
  /**
   * MIDI note numbers **sounded** by the diagram drawn for
   * `(chord, instrument)` — the audio companion to `chordDiagramSvg`, used to
   * audition a diagram as exactly the shape it depicts. Returns `null` /
   * `undefined` when no diagram is available for the chord.
   */
  diagramPitches: (
    chord: string,
    instrument: string,
    options?: { defines?: ChordDefine[] },
  ) => Uint8Array | null | undefined;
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
 * the same cap inside `resolve_orientation`, so this JS-side check is
 * defense-in-depth: it clears wildly oversized strings before they
 * cross the wasm ABI rather than relying solely on the Rust side. The
 * `ChordDiagramOrientation` type already constrains TS callers to the
 * two short literals; this guard catches hostile direct callers that
 * cast around the type.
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

/** Options accepted by {@link useChordDiagramPitches}. */
export interface UseChordDiagramPitchesOptions {
  /** Instrument family. Defaults to `"guitar"`. */
  instrument?: ChordDiagramInstrument;
  /** Song-level `{define}` voicings, as for {@link useChordDiagram}. */
  defines?: ReadonlyArray<ChordDefine>;
  /** Pass `false` to skip the lookup. Defaults to `true`. */
  enabled?: boolean;
}

/** State exposed by {@link useChordDiagram}. */
export interface ChordDiagramResult {
  /**
   * Inline SVG string, or `null` when the voicing database has no
   * entry for this (chord, instrument) pair. Consumers typically
   * render a "chord not found" fallback when this is `null`.
   */
  svg: string | null;
  /** `true` while the WASM module loads or a lookup is in flight. */
  loading: boolean;
  /**
   * Set when the instrument is rejected by the underlying renderer
   * or when WASM init fails. Unknown chords are NOT errors —
   * they surface via `svg === null`.
   */
  error: Error | null;
}

/**
 * WASM loader injected by tests. Production callers take the
 * default, which lazy-loads `@chordsketch/wasm`.
 *
 * @internal
 */
export type ChordDiagramWasmLoader = () => Promise<DiagramRenderer>;

// Two-step cast through `unknown` — the wasm module's TS types,
// when resolved against the `chordsketch-wasm` JS bundle (which is
// what host bundlers see), do not formally include
// `chordDiagramSvg`'s typed signature even though the export is
// present at runtime. The `DiagramRenderer` shape models the
// runtime contract; consumers that pass their own loader are
// expected to satisfy it directly.
//
// Asymmetry note: a single-step `as Promise<T>` cast on a dynamic
// `import('@chordsketch/wasm')` would surface a `TS2352` if the
// real wasm-pack declarations supersede the ambient shim
// (`wasm-shim.d.ts`, #2540) with a shape incompatible with `T`.
// The `unknown` step here erases shape conformance by construction,
// so the cast at this site cannot carry that divergence-detection
// responsibility — it lives in the runtime test against a stubbed
// renderer instead.
const defaultLoader: ChordDiagramWasmLoader = () =>
  import('@chordsketch/wasm') as unknown as Promise<DiagramRenderer>;

/**
 * Look up an SVG chord diagram for `(chord, instrument)` via
 * `@chordsketch/wasm`. The WASM module is loaded lazily and
 * cached per hook instance. Results are keyed against the
 * argument tuple so a re-render with the same inputs is a no-op.
 *
 * `options.defines` is an optional list of `{ name, raw }` voicings
 * extracted from the song's `{define: …}` directives — pass them
 * in to make `<ChordDiagram>` honour user-defined voicings
 * the same way the Rust HTML renderer does. Omitting it keeps the
 * built-in-voicings-only behaviour.
 *
 * ```ts
 * const { svg, loading, error } = useChordDiagram('Am', { instrument: 'guitar' });
 * ```
 */
export function useChordDiagram(
  chord: string,
  options: UseChordDiagramOptions = {},
  loader: ChordDiagramWasmLoader = defaultLoader,
): ChordDiagramResult {
  const { instrument = 'guitar', defines, orientation, compact } = options;
  const [svg, setSvg] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<Error | null>(null);

  const rendererRef = useRef<DiagramRenderer | null>(null);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;

  // `defines` is the per-call list of user-defined voicings.
  // Serialise it to a stable key so the effect doesn't re-fire on
  // every render when callers pass a fresh array reference with
  // the same contents.
  const definesKey = defines ? JSON.stringify(defines) : '';

  useEffect(() => {
    let cancelled = false;

    const run = async (): Promise<void> => {
      setLoading(true);
      try {
        if (rendererRef.current === null) {
          const mod = await loaderRef.current();
          await initWasm(mod);
          if (cancelled) return;
          rendererRef.current = mod;
        }
        const renderer = rendererRef.current;
        // Clear oversized orientation strings before crossing the
        // wasm ABI — see `MAX_ORIENTATION_INPUT_LEN`. A hostile
        // direct caller that bypasses the TS `ChordDiagramOrientation`
        // constraint with `as` cannot force the wasm side into an
        // allocation it would otherwise reject.
        const safeOrientation =
          typeof orientation === 'string' && orientation.length > MAX_ORIENTATION_INPUT_LEN
            ? null
            : (orientation ?? null);
        const result = renderer.chordDiagramSvg(chord, instrument, {
          defines: defines?.map(({ name, raw }) => ({ name, raw })),
          orientation: safeOrientation,
          compact,
        });
        if (cancelled) return;
        setSvg(result ?? null);
        setError(null);
      } catch (e) {
        if (cancelled) return;
        const err = e instanceof Error ? e : new Error(String(e));
        setError(err);
        // Clear previous SVG so a bad instrument does not keep
        // showing the previous chord's diagram — unlike
        // `<ChordSheet>`, diagrams are tiny / per-chord, and
        // keeping a stale image alongside an instrument-mismatch
        // error would be visually confusing.
        setSvg(null);
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    };

    void run();

    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- definesKey stands in for the defines array, whose identity changes every render
  }, [chord, instrument, definesKey, orientation, compact]);

  return { svg, loading, error };
}

/**
 * Resolve the MIDI note numbers a chord **diagram** sounds for
 * `(chord, instrument)` via `@chordsketch/wasm`'s `diagramPitches`, so a
 * diagram can be auditioned as exactly the voicing it draws (the per-string
 * fretted pitches, or the keyboard's highlighted keys) rather than the
 * name-derived block voicing `chordPitches` returns.
 *
 * Returns `null` until the lookup resolves, when no diagram is available for
 * the chord, or when `enabled` is `false`. Callers should fall back to the
 * chord-name play path when this is `null` so audio degrades gracefully.
 *
 * `options.enabled` gates the wasm work: pass `false` (e.g. when chord-audio is off)
 * to skip the lookup entirely. The hook is still called unconditionally per
 * the rules of hooks.
 *
 * ```ts
 * const pitches = useChordDiagramPitches('Am', { defines, enabled: audioOn });
 * ```
 */
export function useChordDiagramPitches(
  chord: string,
  options: UseChordDiagramPitchesOptions = {},
  loader: ChordDiagramWasmLoader = defaultLoader,
): number[] | null {
  const { instrument = 'guitar', defines, enabled = true } = options;
  const [pitches, setPitches] = useState<number[] | null>(null);

  const rendererRef = useRef<DiagramRenderer | null>(null);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;

  const definesKey = defines ? JSON.stringify(defines) : '';

  useEffect(() => {
    if (!enabled) {
      setPitches(null);
      return;
    }
    let cancelled = false;

    const run = async (): Promise<void> => {
      try {
        if (rendererRef.current === null) {
          const mod = await loaderRef.current();
          await initWasm(mod);
          if (cancelled) return;
          rendererRef.current = mod;
        }
        const raw = rendererRef.current.diagramPitches(chord, instrument, {
          defines: defines?.map(({ name, raw }) => ({ name, raw })),
        });
        if (cancelled) return;
        setPitches(raw ? Array.from(raw) : null);
      } catch {
        // A bad instrument / wasm init failure leaves audio on the fallback
        // path rather than surfacing here — the SVG hook owns error display.
        if (!cancelled) setPitches(null);
      }
    };

    void run();

    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- definesKey stands in for the defines array, whose identity changes every render
  }, [chord, instrument, definesKey, enabled]);

  return pitches;
}
