// Default section-label prompt + delete-confirm hooks used by
// `<IrealBarGrid>`'s structural editing. Sister-site to
// `packages/ui-irealb-editor/src/index.ts`'s
// `defaultPromptSectionLabel` / `defaultConfirmDeleteSection` /
// `parseSectionLabel`. Kept in their own file so
// tests can inject overrides without re-importing the main
// `<IrealBarGrid>` module.

import type { IrealSectionLabel } from './ireal-ast';
import { formatSectionLabelForPrompt } from './ireal-bar-grid-defaults';

/**
 * Parse a free-text section label into the `IrealSectionLabel` that an
 * `irealb://` URL gives back. A URL stores one character per label, so
 * only the first one counts (`V` is a verse and `I` an intro), and the
 * editor shows what is saved. Empty input is treated as cancellation
 * (returns `null`).
 *
 * Sister-site: `packages/ui-irealb-editor/src/index.ts`
 * `parseSectionLabel`.
 */
export function parseIrealSectionLabel(s: string): IrealSectionLabel | null {
  const [first] = s.trim();
  if (first === undefined) return null;
  if (!/^[a-z]$/i.test(first)) return { kind: 'custom', value: first };
  const letter = first.toUpperCase();
  if (letter === 'V') return { kind: 'verse' };
  if (letter === 'I') return { kind: 'intro' };
  return { kind: 'letter', value: letter };
}

/**
 * Default `promptSectionLabel`: ask via `window.prompt`, parse the
 * reply through `parseIrealSectionLabel`. Empty / cancelled returns
 * `null`. Sister-site: `packages/ui-irealb-editor/src/index.ts`
 * `defaultPromptSectionLabel`.
 *
 * Hosts that need a styled prompt (e.g. a custom modal dialog) can
 * override via `<IrealBarGrid>`'s `promptSectionLabel` prop. The
 * default is `window.prompt` to keep the package's runtime
 * dependency footprint at zero — adding a styled prompt would
 * require a dialog primitive every host would have to opt into.
 */
export function defaultPromptSectionLabel(
  current: IrealSectionLabel | null,
): IrealSectionLabel | null {
  const seed = current !== null ? formatSectionLabelForPrompt(current) : 'A';
  const reply = window.prompt(
    'Section label (A–Z, Verse, Intro, or one other character):',
    seed,
  );
  if (reply === null) return null;
  return parseIrealSectionLabel(reply);
}

/**
 * Default delete-section confirmation. Sister-site:
 * `packages/ui-irealb-editor/src/index.ts`
 * `defaultConfirmDeleteSection`.
 */
export function defaultConfirmDeleteSection(label: IrealSectionLabel): boolean {
  return window.confirm(`Delete section "${formatSectionLabelForPrompt(label)}"?`);
}
