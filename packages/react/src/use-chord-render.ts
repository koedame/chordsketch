import { useEffect, useRef, useState } from 'react';

import { initWasm } from './wasm-init';

// Narrow subset of the `@chordsketch/wasm` module surface this hook
// touches. Defined structurally (rather than re-exported from the
// WASM package) so the React bundle does not pull the WASM glue
// into its type graph — the actual module is dynamically imported
// at runtime. Keep in sync with the paired stub in
// `tests/helpers/wasm-stub.ts`.
interface ChordRenderer {
  /** Browser-build init; absent on the Node build (`initWasm` copes with both). */
  default?: unknown;
  render_html_body: (input: string) => string;
  render_text: (input: string) => string;
  render_html_body_with_options: (
    input: string,
    options: { transpose?: number; config?: string },
  ) => string;
  render_text_with_options: (
    input: string,
    options: { transpose?: number; config?: string },
  ) => string;
}

/** Options accepted by the render call. */
export interface ChordRenderOptions {
  /** Semitone transposition offset (reduced modulo 12 by the renderer). */
  transpose?: number;
  /**
   * Configuration preset name (e.g. `"guitar"`, `"ukulele"`) or
   * inline RRJSON configuration string.
   */
  config?: string;
}

/** Supported render targets. */
export type ChordRenderFormat = 'html' | 'text';

/** Options accepted by {@link useChordRender}. */
export interface UseChordRenderOptions extends ChordRenderOptions {
  /** Render target. Defaults to `"html"`. */
  format?: ChordRenderFormat;
}

/** Result state returned by {@link useChordRender}. */
export interface ChordRenderResult {
  /**
   * Rendered output. `null` while WASM is initialising or while the
   * render is in flight.
   */
  output: string | null;
  /** `true` while the WASM module is loading or the render is in flight. */
  loading: boolean;
  /**
   * The most recent render error (parse error, WASM init failure,
   * etc.), or `null` if the last render succeeded. Consumers render
   * this rather than letting the component throw.
   */
  error: Error | null;
}

/**
 * Injected WASM loader. Tests pass a structurally-compatible stub;
 * production callers take the default, which lazy-loads
 * `@chordsketch/wasm`.
 *
 * @internal
 */
export type ChordWasmLoader = () => Promise<ChordRenderer>;

const defaultLoader: ChordWasmLoader = () =>
  import('@chordsketch/wasm') as Promise<ChordRenderer>;

/**
 * Render a ChordPro source to an HTML fragment or plain text via
 * `@chordsketch/wasm`. The WASM module is loaded once per hook
 * instance (lazy) and reused across re-renders; the render result is
 * memoised against `(source, format, transpose, config)` so a render
 * that does not change inputs is not repeated.
 *
 * Render errors are surfaced via the returned `error` state, not
 * thrown — the hook keeps the previous `output` visible so a
 * transient invalid edit does not blank the preview. Consumers
 * decide whether to display the error inline, toast it, or ignore.
 *
 * The HTML output is the body of the song only (`render_html_body`),
 * with no `<!DOCTYPE>`, `<html>` or `<style>`, so it can be placed
 * inside a live page. It carries no styling of its own; use
 * `<ChordSheet>`, or supply the renderer's stylesheet yourself.
 *
 * ```ts
 * const { output, loading, error } = useChordRender(source, { transpose: 2 });
 * ```
 */
export function useChordRender(
  source: string,
  options: UseChordRenderOptions = {},
  loader: ChordWasmLoader = defaultLoader,
): ChordRenderResult {
  const [output, setOutput] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<Error | null>(null);

  const rendererRef = useRef<ChordRenderer | null>(null);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;

  const { format = 'html', transpose, config } = options;

  useEffect(() => {
    // Guard against a late-resolving render overwriting a more
    // recent one — if the inputs change while we are awaiting the
    // renderer, the outer effect reruns, this flag flips, and the
    // in-flight render becomes a no-op.
    let cancelled = false;

    const run = async (): Promise<void> => {
      setLoading(true);
      try {
        if (rendererRef.current === null) {
          const mod = await loaderRef.current();
          await initWasm(mod);
          // Cache the renderer BEFORE the cancellation guard so a
          // subsequent effect (source change mid-init) can reuse
          // the already-loaded module — otherwise rendererRef stays
          // null and we re-run init on the next render. See #2154.
          rendererRef.current = mod;
          if (cancelled) return;
        }
        const renderer = rendererRef.current;
        const hasOptions = transpose !== undefined || config !== undefined;
        let rendered: string;
        if (format === 'html') {
          rendered = hasOptions
            ? renderer.render_html_body_with_options(source, { transpose, config })
            : renderer.render_html_body(source);
        } else {
          rendered = hasOptions
            ? renderer.render_text_with_options(source, { transpose, config })
            : renderer.render_text(source);
        }
        if (cancelled) return;
        setOutput(rendered);
        setError(null);
      } catch (e) {
        if (cancelled) return;
        const err = e instanceof Error ? e : new Error(String(e));
        setError(err);
        // Deliberately keep the previous `output` so a momentarily
        // invalid edit (e.g. half-typed directive) does not blank
        // the preview. Consumers can render `error` alongside the
        // stale output if they want to surface the issue.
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
    // `loader` intentionally excluded from the dependency array —
    // see `use-pdf-export.ts` for the identical pattern and
    // rationale (inline loaders would invalidate the effect every
    // render).
  }, [source, format, transpose, config]);

  return { output, loading, error };
}
