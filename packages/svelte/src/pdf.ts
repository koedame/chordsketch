// @chordsketch/svelte/pdf — PDF export surface, split from the main
// entry point so that bundlers which resolve dynamic `import()`
// calls at build time (webpack, Turbopack) do not force every
// consumer of `@chordsketch/svelte` to install the heavy
// `@chordsketch/wasm-export` peer. Import from here only if you use
// `<PdfExport>` / `usePdfExport`, and install
// `@chordsketch/wasm-export` alongside this package.

export { default as PdfExport, PDF_EXPORT_DEFAULT_LABEL } from './PdfExport.svelte';
export {
  usePdfExport,
  type PdfExportOptions,
  type UsePdfExportResult,
  type WasmLoader,
} from './use-pdf-export.svelte';
