// Kept in its own module, imported only by the `./pdf` entry. A
// bundler that resolves dynamic `import()` calls at build time
// (webpack, Turbopack) would otherwise require the optional
// `@chordsketch/wasm-export` peer from every consumer of the package.

/**
 * Lazy import of `@chordsketch/wasm-export` — the heavy bundle that
 * owns the PDF renderer. Kept separate from
 * `defaultWasmLoader` so a consumer that never exports never
 * downloads it.
 *
 * @internal
 */
export function defaultWasmExportLoader<T>(): Promise<T> {
  return import('@chordsketch/wasm-export') as unknown as Promise<T>;
}
