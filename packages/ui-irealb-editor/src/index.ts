// `@chordsketch/ui-irealb-editor` — public entry point.
//
// `createIrealbEditor(options)` builds an `EditorAdapter`-shaped
// object that hosts mount into their own DOM tree. The adapter
// contract (see {@link EditorAdapter} below) is self-contained —
// any host that implements `getValue` / `setValue` / `onChange` /
// `destroy` / `element` can embed the editor. The adapter:
//
//   1. Parses `options.initialValue` (an `irealb://` URL) via the
//      injected `wasm.parseIrealb`.
//   2. Renders a header form (title / composer / style / key / time
//      / tempo / transpose) plus a read-only bar grid that shows
//      each bar's chords joined by spaces.
//   3. On every header-form mutation, re-serialises the song to a
//      URL via `wasm.serializeIrealb` and dispatches the resulting
//      string to every `onChange` subscriber.
//
// As of #2364, bar cells are interactive — clicking opens a popover
// dialog that edits every field of the underlying `Bar` (start /
// end barlines, chord rows, optional N-th ending number, optional
// musical symbol). Structural section / bar edits arrive in #2365,
// keyboard navigation + ARIA in #2368.

import type { Bar, IrealDocument, IrealSong, Section, SectionLabel } from './ast.js';
import { clearChildren, el } from './dom.js';
import { openBarPopover, type BarPopoverHandle } from './popover.js';
import {
  render,
  type ActiveBarRef,
  type RenderHandle,
  type StructuralOps,
} from './render.js';
import { IrealbEditorState, type IrealbWasm, makeStateFromUrl } from './state.js';

export type { IrealDocument, IrealSong, MusicalSymbol, SectionLabel } from './ast.js';
export { canonicalSymbolText } from './ast.js';
export type { IrealbWasm } from './state.js';
export { SAMPLE_IREALB } from './sample.js';

/** Self-contained `EditorAdapter` contract this package exports.
 * Hosts implement (or wrap) this interface to embed the iReal Pro
 * editor — the contract has no dependency on any other workspace
 * package. The shape is deliberately minimal so any host that can
 * mount a DOM element and observe value changes can integrate the
 * editor; the canonical React-side host is `@chordsketch/react`'s
 * `<IrealProEditor>`. */
export interface EditorAdapter {
  element: HTMLElement;
  getValue(): string;
  setValue(value: string): void;
  onChange(handler: (value: string) => void): () => void;
  focus?(): void;
  destroy(): void;
}

/** Options accepted by {@link createIrealbEditor}. The two leading
 * fields (`initialValue` / `placeholder`) match the conventional
 * editor-factory shape a host typically wraps this constructor in;
 * the host supplies `wasm` once at mount time. */
export interface CreateIrealbEditorOptions {
  /** Initial `irealb://` URL. Empty string seeds an empty chart
   * (`makeEmptySong()` below) instead of throwing. */
  initialValue: string;
  /** Reserved for parity with the conventional editor-factory
   * shape; currently unused — the iReal editor does not have a
   * single text-input placeholder. */
  placeholder?: string;
  /** Injected wasm bridge. The host (playground / desktop /
   * tests) supplies an object whose two methods come from
   * `@chordsketch/wasm`'s `parseIrealb` / `serializeIrealb`. */
  wasm: IrealbWasm;
  /** Optional override for the section-label prompt (#2365). The
   * default uses `window.prompt` to ask for `"A"` / `"Verse"` /
   * `"Chorus"` / `"Intro"` / `"Outro"` / `"Bridge"` / single
   * letter / arbitrary text; tests inject a stub that returns a
   * canned label without blocking on the modal prompt. Returning
   * `null` cancels the operation (no AST mutation). */
  promptSectionLabel?: (current: SectionLabel | null) => SectionLabel | null;
  /** Optional override for the delete-section confirmation
   * (#2365). Defaults to `window.confirm`. Tests inject a stub
   * that returns a canned boolean. Returning `false` cancels the
   * delete (no AST mutation). */
  confirmDeleteSection?: (label: SectionLabel) => boolean;
}

/** Build an `EditorAdapter` mounted inside a freshly-created `<div>`.
 * Caller appends `adapter.element` into the desired DOM container. */
export function createIrealbEditor(options: CreateIrealbEditorOptions): EditorAdapter {
  const {
    initialValue,
    wasm,
    promptSectionLabel = defaultPromptSectionLabel,
    confirmDeleteSection = defaultConfirmDeleteSection,
  } = options;

  const element = document.createElement('div');
  element.classList.add('irealb-editor');

  // ARIA live region for structural-edit announcements (#2368). Held
  // outside the grid so a re-render of `.irealb-editor__grid` does
  // not detach it — `aria-live` regions whose nodes are removed and
  // re-added in the same task can fail to announce on some screen
  // readers (NVDA in particular). The region carries a visually-
  // hidden class via `style.css` so it stays in the accessibility
  // tree without occupying layout.
  const liveRegion = el('div', {
    class: 'irealb-editor__sr-only irealb-editor__live',
    attrs: { 'aria-live': 'polite', 'aria-atomic': 'true' },
  });
  element.appendChild(liveRegion);

  /** Push a single sentence into the live region. Read by polite
   * screen readers after the next idle tick. We blank the region
   * first so two consecutive identical messages still announce —
   * `aria-live="polite"` only fires when the text content changes,
   * so the no-op assignment of the same string would otherwise be
   * silent. */
  const announce = (message: string): void => {
    if (destroyed) return;
    liveRegion.textContent = '';
    // Defer the actual text by a microtask so the screen reader
    // observes the empty-then-populated transition as a change.
    queueMicrotask(() => {
      if (destroyed) return;
      liveRegion.textContent = message;
    });
  };

  const state = initialValue.length > 0
    ? makeStateFromUrl(wasm, initialValue)
    : new IrealbEditorState(wasm, makeEmptyDocument());

  const changeHandlers = new Set<(value: string) => void>();
  let renderHandle: RenderHandle | null = null;
  let popoverHandle: BarPopoverHandle | null = null;
  let destroyed = false;
  // Roving-tabindex active bar (#2368). `null` when the chart has no
  // bars (an empty section or a song with no sections at all). The
  // adapter is the source of truth — `render()` reads this to mark
  // exactly one cell with `tabindex="0"` and updates it via the
  // `setActiveBar` callback when the user focuses a different cell.
  let activeBar: ActiveBarRef | null = null;
  const setActiveBar = (ref: ActiveBarRef): void => {
    activeBar = ref;
  };
  /** Clamp `activeBar` to the current `state.song` shape. Called at
   * the top of every render pass so a structural edit (delete bar /
   * delete section) does not leave the active ref pointing at a
   * non-existent cell — the would-be focused button would silently
   * lose its `tabindex="0"` slot and the grid would have zero Tab
   * stops. Empty grids set `activeBar` to `null`. */
  const reconcileActiveBar = (): void => {
    const sections = state.song.sections;
    if (sections.length === 0) {
      activeBar = null;
      return;
    }
    if (activeBar === null) {
      // Default to the first bar of the first section that has any
      // bars; fall back to (0, 0) so the grid still has one Tab
      // stop even when every section is empty.
      for (let s = 0; s < sections.length; s += 1) {
        const section = sections[s];
        if (section && section.bars.length > 0) {
          activeBar = { secIndex: s, barIndex: 0 };
          return;
        }
      }
      activeBar = { secIndex: 0, barIndex: 0 };
      return;
    }
    const sec = sections[activeBar.secIndex];
    if (!sec || sec.bars.length === 0) {
      // The active section was deleted or emptied. Re-anchor on the
      // first non-empty section, or at (0, 0) if every section is
      // empty.
      for (let s = 0; s < sections.length; s += 1) {
        const section = sections[s];
        if (section && section.bars.length > 0) {
          activeBar = { secIndex: s, barIndex: 0 };
          return;
        }
      }
      activeBar = { secIndex: 0, barIndex: 0 };
      return;
    }
    if (activeBar.barIndex >= sec.bars.length) {
      // The active bar was beyond the (possibly truncated) section's
      // tail; clamp to the new last bar.
      activeBar = { secIndex: activeBar.secIndex, barIndex: sec.bars.length - 1 };
    }
  };

  const fireUserEdit = (): void => {
    if (destroyed) return;
    // Form-event handlers in render.ts only assign known-valid
    // primitives (range-checked numerics, allow-listed enum values,
    // free-text strings) to the AST. The AST therefore stays in a
    // serialisable state across every user edit, so toUrl() is
    // expected to succeed. A throw here means a bug — either in
    // this package's mutation logic or in the wasm serialiser —
    // that we want surfaced, not swallowed. Let the throw propagate
    // out of the DOM event handler; the host's window.onerror /
    // ErrorBoundary equivalent picks it up.
    const url = state.toUrl();
    for (const handler of changeHandlers) handler(url);
  };

  // Bar-popover open callback. The renderer hands us the `bar` plus
  // its (sectionIndex, barIndex) so we can splice the saved value
  // back into the AST without rebuilding it from object identity
  // (which would break after a setValue rebuild). One popover at a
  // time — clicking a second cell while a popover is open closes
  // the first; this avoids stacked dialogs and keeps focus
  // management deterministic.
  const handleOpenPopover = (
    bar: Bar,
    anchor: HTMLElement,
    secIndex: number,
    barIndex: number,
  ): void => {
    if (destroyed) return;
    if (popoverHandle !== null) {
      popoverHandle.dispose();
      popoverHandle = null;
    }
    popoverHandle = openBarPopover({
      container: element,
      bar,
      anchor,
      onSave: (next: Bar) => {
        const section = state.song.sections[secIndex];
        if (!section) return;
        if (barIndex < 0 || barIndex >= section.bars.length) return;
        section.bars[barIndex] = next;
        // Re-render so the bar cell reflects the new chord/text and
        // so the next click anchors on the freshly-mounted button.
        renderNow();
        // Return focus to the rebuilt bar cell so keyboard users
        // keep their navigation position. The original `anchor`
        // button is detached by `renderNow()` (clearChildren +
        // full grid rebuild), so `dispose()` cannot return focus
        // there; we must locate the new cell before `dispose()`
        // runs. Compute the cell's global index by summing bar
        // counts for all preceding sections.
        let globalOffset = 0;
        for (let s = 0; s < secIndex; s++) {
          globalOffset += state.song.sections[s]?.bars.length ?? 0;
        }
        const cells = element.querySelectorAll<HTMLButtonElement>('.irealb-editor__bar');
        const newCell = cells[globalOffset + barIndex];
        if (newCell) newCell.focus();
        fireUserEdit();
      },
      onClose: () => {
        popoverHandle = null;
      },
    });
  };

  // Structural ops (#2365). Each mutation closes the popover (a
  // grid rebuild detaches the popover's anchor anyway), splices /
  // mutates `state.song`, then re-renders + fires onChange. The
  // "delete section" path consults the host-supplied
  // `confirmDeleteSection`; the "rename" / "add section" paths
  // consult `promptSectionLabel`. Rename uses the existing label
  // as the prompt seed; add uses `null` to signal "no current
  // label."
  //
  // Focus restoration: every op finishes with `renderNow()`, which
  // detaches the just-clicked button. Without explicit follow-up,
  // focus drops to <body> and a keyboard user repeating Move-up
  // has to mouse back to the button between presses. The
  // `focusAfterRender` helper locates the freshly-mounted button
  // by `data-section-index` / `data-bar-index` (both already
  // emitted by render.ts) so focus follows the moved item; for
  // delete ops it falls back to the next-sibling item (or the
  // previous, if the deleted item was last). Mirrors the popover
  // Save focus-restoration introduced for #2364.
  const dismissPopover = (): void => {
    if (popoverHandle !== null) {
      popoverHandle.dispose();
      popoverHandle = null;
    }
  };

  /** Re-focus the first non-disabled button matching one of
   * `selectors` inside `element`, in priority order. Skips
   * `<button disabled>` (jsdom + browsers both refuse to focus a
   * disabled button) so a move op that lands an item on an
   * endpoint (where the same-direction button is disabled) falls
   * through to a sensible alternative. No-op if every selector
   * misses or matches only disabled elements. */
  const focusAfterRender = (selectors: string[]): void => {
    for (const selector of selectors) {
      const target = element.querySelector<HTMLElement>(selector);
      if (!target) continue;
      if (target instanceof HTMLButtonElement && target.disabled) continue;
      target.focus();
      return;
    }
  };

  // Selectors below are scoped to `.irealb-editor__section` /
  // `.irealb-editor__bar-wrapper` so a host that wraps the editor in
  // a container that re-uses `data-section-index` / `data-bar-index`
  // (e.g. an outer "song book" widget) does not match foreign nodes
  // and steal focus from the editor's own buttons.

  /** Locate the freshly-mounted "Move section up/down" / "Rename
   * section" / "Delete section" button on a specific section. */
  const sectionActionSelector = (secIndex: number, ariaLabel: string): string =>
    `.irealb-editor__section[data-section-index="${secIndex}"] ` +
    `button[aria-label="${ariaLabel}"]`;

  /** Locate the freshly-mounted "Move bar left/right" / "Delete bar"
   * button on a specific bar. */
  const barActionSelector = (
    secIndex: number,
    barIndex: number,
    ariaLabel: string,
  ): string =>
    `.irealb-editor__section[data-section-index="${secIndex}"] ` +
    `.irealb-editor__bar-wrapper[data-bar-index="${barIndex}"] ` +
    `button[aria-label="${ariaLabel}"]`;

  // The op closures reference `renderNow` and `focusAfterRender`,
  // which are declared further down in this function. The closures
  // capture them lexically; reads happen only when an op fires
  // (i.e. on user click), well after the `let` / `const` bindings
  // are initialised, so the temporal-dead-zone window is unreachable
  // in practice. Do NOT reorder the declarations to put `renderNow`
  // above `ops` without first verifying nothing in the construction
  // path calls into `ops`.
  const ops: StructuralOps = {
    addSection: () => {
      if (destroyed) return;
      const label = promptSectionLabel(null);
      if (label === null) return;
      dismissPopover();
      const newIndex = state.song.sections.length;
      state.song.sections.push(makeDefaultSection(label));
      renderNow();
      fireUserEdit();
      announce(`Section ${formatSectionLabelForPrompt(label)} added`);
      // Focus the new section's "Move section up" button — the
      // closest analogue to the just-clicked "+ Add section"
      // trailer (which does not exist on a per-section basis).
      focusAfterRender([
        sectionActionSelector(newIndex, 'Move section up'),
        sectionActionSelector(newIndex, 'Rename section'),
      ]);
    },
    renameSection: (secIndex, current) => {
      if (destroyed) return;
      const section = state.song.sections[secIndex];
      if (!section) return;
      const next = promptSectionLabel(current);
      if (next === null) return;
      // No-op if the label is structurally unchanged. Suppresses a
      // duplicate-URL onChange dispatch that subscribers cannot
      // distinguish from a real edit.
      if (sectionLabelEquals(current, next)) return;
      dismissPopover();
      section.label = next;
      renderNow();
      fireUserEdit();
      announce(
        `Section renamed from ${formatSectionLabelForPrompt(current)} ` +
          `to ${formatSectionLabelForPrompt(next)}`,
      );
      focusAfterRender([sectionActionSelector(secIndex, 'Rename section')]);
    },
    deleteSection: (secIndex) => {
      if (destroyed) return;
      const section = state.song.sections[secIndex];
      if (!section) return;
      if (!confirmDeleteSection(section.label)) return;
      const removedLabel = section.label;
      dismissPopover();
      state.song.sections.splice(secIndex, 1);
      renderNow();
      fireUserEdit();
      announce(`Section ${formatSectionLabelForPrompt(removedLabel)} deleted`);
      // Focus the next-sibling section's "Delete section" button
      // (the same kind that was just activated). If the deleted
      // section was the last one, focus the new last section's
      // button instead. If no sections remain, focus the
      // "+ Add section" trailer.
      const remaining = state.song.sections.length;
      if (remaining === 0) {
        focusAfterRender(['.irealb-editor__add-section']);
      } else {
        const nextIndex = secIndex < remaining ? secIndex : remaining - 1;
        focusAfterRender([sectionActionSelector(nextIndex, 'Delete section')]);
      }
    },
    moveSectionUp: (secIndex) => {
      if (destroyed) return;
      if (secIndex <= 0 || secIndex >= state.song.sections.length) return;
      dismissPopover();
      const cur = state.song.sections[secIndex] as Section;
      const prev = state.song.sections[secIndex - 1] as Section;
      state.song.sections[secIndex - 1] = cur;
      state.song.sections[secIndex] = prev;
      // Re-anchor the roving-tabindex active bar against the moved
      // sections so the user's "I was on this bar" position follows
      // the section content rather than the numeric index. Without
      // this, swapping sections would leave `activeBar.secIndex`
      // pointing at the same number — which now references a
      // different section's content. (#2389 review L2.)
      if (activeBar !== null) {
        if (activeBar.secIndex === secIndex) {
          activeBar = { secIndex: secIndex - 1, barIndex: activeBar.barIndex };
        } else if (activeBar.secIndex === secIndex - 1) {
          activeBar = { secIndex, barIndex: activeBar.barIndex };
        }
      }
      renderNow();
      fireUserEdit();
      announce(
        `Section ${formatSectionLabelForPrompt(cur.label)} moved up`,
      );
      // The moved section is now at secIndex - 1. Focus its
      // "Move section up" button so a repeat-press keeps moving
      // the same section upward.
      focusAfterRender([
        sectionActionSelector(secIndex - 1, 'Move section up'),
        sectionActionSelector(secIndex - 1, 'Move section down'),
        sectionActionSelector(secIndex - 1, 'Rename section'),
      ]);
    },
    moveSectionDown: (secIndex) => {
      if (destroyed) return;
      if (secIndex < 0 || secIndex >= state.song.sections.length - 1) return;
      dismissPopover();
      const cur = state.song.sections[secIndex] as Section;
      const next = state.song.sections[secIndex + 1] as Section;
      state.song.sections[secIndex + 1] = cur;
      state.song.sections[secIndex] = next;
      // Re-anchor the roving-tabindex active bar — see moveSectionUp
      // for the rationale. (#2389 review L2.)
      if (activeBar !== null) {
        if (activeBar.secIndex === secIndex) {
          activeBar = { secIndex: secIndex + 1, barIndex: activeBar.barIndex };
        } else if (activeBar.secIndex === secIndex + 1) {
          activeBar = { secIndex, barIndex: activeBar.barIndex };
        }
      }
      renderNow();
      fireUserEdit();
      announce(
        `Section ${formatSectionLabelForPrompt(cur.label)} moved down`,
      );
      focusAfterRender([
        sectionActionSelector(secIndex + 1, 'Move section down'),
        sectionActionSelector(secIndex + 1, 'Move section up'),
        sectionActionSelector(secIndex + 1, 'Rename section'),
      ]);
    },
    addBar: (secIndex) => {
      if (destroyed) return;
      const section = state.song.sections[secIndex];
      if (!section) return;
      dismissPopover();
      const newBarIndex = section.bars.length;
      section.bars.push(makeDefaultBar());
      renderNow();
      fireUserEdit();
      announce(
        `Bar ${newBarIndex + 1} added to section ${formatSectionLabelForPrompt(section.label)}`,
      );
      // Focus the new bar's edit button (its <button class="bar">).
      focusAfterRender([
        `.irealb-editor__section[data-section-index="${secIndex}"] ` +
          `.irealb-editor__bar-wrapper[data-bar-index="${newBarIndex}"] ` +
          `.irealb-editor__bar`,
      ]);
    },
    deleteBar: (secIndex, barIndex) => {
      if (destroyed) return;
      const section = state.song.sections[secIndex];
      if (!section) return;
      if (barIndex < 0 || barIndex >= section.bars.length) return;
      const removedBarNumber = barIndex + 1;
      const sectionLabel = section.label;
      dismissPopover();
      section.bars.splice(barIndex, 1);
      renderNow();
      fireUserEdit();
      announce(
        `Bar ${removedBarNumber} deleted from section ${formatSectionLabelForPrompt(sectionLabel)}`,
      );
      // Focus the next-sibling bar's Delete button (or the new
      // last bar's, or the section's "+ Add bar" trailer).
      const remaining = section.bars.length;
      if (remaining === 0) {
        focusAfterRender([
          `.irealb-editor__section[data-section-index="${secIndex}"] .irealb-editor__add-bar`,
        ]);
      } else {
        const nextIndex = barIndex < remaining ? barIndex : remaining - 1;
        focusAfterRender([barActionSelector(secIndex, nextIndex, 'Delete bar')]);
      }
    },
    moveBarLeft: (secIndex, barIndex) => {
      if (destroyed) return;
      const section = state.song.sections[secIndex];
      if (!section) return;
      if (barIndex <= 0 || barIndex >= section.bars.length) return;
      dismissPopover();
      const cur = section.bars[barIndex] as Bar;
      const prev = section.bars[barIndex - 1] as Bar;
      section.bars[barIndex - 1] = cur;
      section.bars[barIndex] = prev;
      renderNow();
      fireUserEdit();
      announce(`Bar ${barIndex + 1} moved left`);
      focusAfterRender([
        barActionSelector(secIndex, barIndex - 1, 'Move bar left'),
        barActionSelector(secIndex, barIndex - 1, 'Move bar right'),
        `.irealb-editor__section[data-section-index="${secIndex}"] ` +
          `.irealb-editor__bar-wrapper[data-bar-index="${barIndex - 1}"] ` +
          `.irealb-editor__bar`,
      ]);
    },
    moveBarRight: (secIndex, barIndex) => {
      if (destroyed) return;
      const section = state.song.sections[secIndex];
      if (!section) return;
      if (barIndex < 0 || barIndex >= section.bars.length - 1) return;
      dismissPopover();
      const cur = section.bars[barIndex] as Bar;
      const next = section.bars[barIndex + 1] as Bar;
      section.bars[barIndex + 1] = cur;
      section.bars[barIndex] = next;
      renderNow();
      fireUserEdit();
      announce(`Bar ${barIndex + 1} moved right`);
      focusAfterRender([
        barActionSelector(secIndex, barIndex + 1, 'Move bar right'),
        barActionSelector(secIndex, barIndex + 1, 'Move bar left'),
        `.irealb-editor__section[data-section-index="${secIndex}"] ` +
          `.irealb-editor__bar-wrapper[data-bar-index="${barIndex + 1}"] ` +
          `.irealb-editor__bar`,
      ]);
    },
  };

  // Rebuild target element for the form + grid (separate from
  // `element` so the live region survives across re-renders). The
  // grid container is created once and only its children are
  // rebuilt, matching how `render()` already works on its own root.
  const gridRoot = el('div', { class: 'irealb-editor__root' });
  element.appendChild(gridRoot);

  const renderNow = (): void => {
    if (renderHandle !== null) {
      renderHandle.dispose();
      renderHandle = null;
    }
    reconcileActiveBar();
    renderHandle = render(
      gridRoot,
      state,
      fireUserEdit,
      handleOpenPopover,
      ops,
      activeBar,
      setActiveBar,
    );
  };

  renderNow();

  return {
    element,
    getValue(): string {
      if (destroyed) return '';
      // toUrl() throws on a non-serialisable AST. The form-driven
      // mutation paths cannot produce one (see fireUserEdit's
      // rationale), so reaching the throw branch means a bug. Let
      // it propagate rather than silently masking it as an empty
      // chart — the host can distinguish "no chart loaded" (would
      // call setValue('') first, getValue returns '') from "chart
      // failed to serialise" (a thrown Error) only if we propagate.
      return state.toUrl();
    },
    setValue(value: string): void {
      if (destroyed) return;
      // Per `EditorAdapter` contract: setValue MUST NOT fire
      // onChange — it represents a host-driven load, not a user
      // edit. We rebuild the DOM (so form fields reflect the new
      // state) but do not call `fireUserEdit`. Any open popover
      // is dismissed: it would otherwise reference a Bar from the
      // pre-load AST and on Save corrupt the freshly-loaded chart.
      if (popoverHandle !== null) {
        popoverHandle.dispose();
        popoverHandle = null;
      }
      if (value.length === 0) {
        state.load(makeEmptyDocument());
      } else {
        state.loadFromUrl(value);
      }
      renderNow();
    },
    onChange(handler: (value: string) => void): () => void {
      changeHandlers.add(handler);
      return () => {
        changeHandlers.delete(handler);
      };
    },
    destroy(): void {
      if (destroyed) return;
      destroyed = true;
      if (popoverHandle !== null) {
        popoverHandle.dispose();
        popoverHandle = null;
      }
      if (renderHandle !== null) {
        renderHandle.dispose();
        renderHandle = null;
      }
      changeHandlers.clear();
      clearChildren(element);
    },
  };
}

function makeEmptyDocument(): IrealDocument {
  return { formatVersion: 1, name: null, songs: [makeEmptySong()] };
}

/** Empty-chart factory used for the `initialValue === ''` path and
 * the `setValue('')` path. Mirrors Rust `IrealSong::new`: C major,
 * 4/4, no metadata, no sections. */
function makeEmptySong(): IrealSong {
  return {
    title: '',
    composer: null,
    style: null,
    key_signature: {
      root: { note: 'C', accidental: 'natural' },
      mode: 'major',
    },
    time_signature: {
      numerator: 4,
      denominator: 4,
    },
    tempo: null,
    transpose: 0,
    sections: [],
  };
}

/** Default new bar — single barlines, no chords, no ending, no
 * symbol. Used by `addBar` and by `addSection` (which seeds the
 * new section with one starter bar so the user can immediately
 * click to open the popover). */
function makeDefaultBar(): Bar {
  return {
    start: 'single',
    end: 'single',
    chords: [],
    ending: null,
    symbol: null,
  };
}

/** Default new section: the supplied label + one default bar. */
function makeDefaultSection(label: SectionLabel): Section {
  return { label, bars: [makeDefaultBar()] };
}

/** Structural equality on `SectionLabel`. Used by `renameSection`
 * to suppress a no-op edit (which would otherwise dispatch a
 * duplicate-URL onChange that subscribers cannot distinguish from
 * a real edit). */
function sectionLabelEquals(a: SectionLabel | null, b: SectionLabel | null): boolean {
  if (a === null || b === null) return a === b;
  if (a.kind !== b.kind) return false;
  if (a.kind === 'letter' && b.kind === 'letter') return a.value === b.value;
  if (a.kind === 'custom' && b.kind === 'custom') return a.value === b.value;
  // The remaining kinds (`verse` / `chorus` / `intro` / `outro` /
  // `bridge`) carry no payload, so kind equality is sufficient.
  return true;
}

/** Default `promptSectionLabel`: ask via `window.prompt`, parse the
 * reply into a `SectionLabel`. Empty / cancelled returns `null`.
 * The rules mirror the named variants in `ast.ts` so a user typing
 * `"Verse"` ends up with `{kind: 'verse'}` rather than `{kind:
 * 'custom', value: 'Verse'}`. */
function defaultPromptSectionLabel(current: SectionLabel | null): SectionLabel | null {
  const seed = current !== null ? formatSectionLabelForPrompt(current) : 'A';
  const reply = window.prompt(
    'Section label (A–Z, Verse, Chorus, Intro, Outro, Bridge, or any text):',
    seed,
  );
  if (reply === null) return null;
  return parseSectionLabel(reply);
}

/** Default delete-section confirmation. */
function defaultConfirmDeleteSection(label: SectionLabel): boolean {
  return window.confirm(`Delete section "${formatSectionLabelForPrompt(label)}"?`);
}

/** Map a `SectionLabel` to the string form `defaultPromptSectionLabel`
 * round-trips through. */
function formatSectionLabelForPrompt(label: SectionLabel): string {
  switch (label.kind) {
    case 'letter':
      return label.value;
    case 'verse':
      return 'Verse';
    case 'chorus':
      return 'Chorus';
    case 'intro':
      return 'Intro';
    case 'outro':
      return 'Outro';
    case 'bridge':
      return 'Bridge';
    case 'custom':
      return label.value;
  }
}

/** Parse a free-text section label into the closest `SectionLabel`
 * variant. Empty input is treated as cancellation (returns `null`).
 * Single A–Z letter (case-insensitive, normalised to uppercase) ->
 * `Letter`; named variants (`verse`/`chorus`/`intro`/`outro`/`bridge`,
 * case-insensitive) map to their dedicated variant; anything else
 * falls into `Custom` so unusual labels survive the round trip. */
export function parseSectionLabel(s: string): SectionLabel | null {
  const trimmed = s.trim();
  if (trimmed === '') return null;
  if (trimmed.length === 1) {
    const upper = trimmed.toUpperCase();
    if (upper >= 'A' && upper <= 'Z') {
      return { kind: 'letter', value: upper };
    }
  }
  switch (trimmed.toLowerCase()) {
    case 'verse':
      return { kind: 'verse' };
    case 'chorus':
      return { kind: 'chorus' };
    case 'intro':
      return { kind: 'intro' };
    case 'outro':
      return { kind: 'outro' };
    case 'bridge':
      return { kind: 'bridge' };
  }
  return { kind: 'custom', value: trimmed };
}
