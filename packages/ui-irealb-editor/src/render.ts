// Pure DOM renderer for `IrealbEditorState`. `render(state, onUserEdit)`
// appends the form + read-only bar grid to a freshly-created root
// element, wires `input` / `change` listeners on the form fields so a
// user edit mutates `state.song` in place and calls `onUserEdit`, and
// returns the root + a `dispose` function that releases the listeners.
//
// The design is intentionally diff-free: every `setValue` in the
// editor adapter calls `dispose` then re-runs `render` rather than
// patching individual nodes. iRealb chart edits do not happen at
// keystroke speed (the user is changing metadata fields one click at
// a time), so the simpler "rebuild on demand" path stays well under
// any perceptible latency floor and avoids the bookkeeping cost a
// real diff would impose.

import type {
  Accidental,
  Bar,
  Chord,
  ChordQuality,
  ChordRoot,
  KeyMode,
  Section,
  SectionLabel,
} from './ast.js';
import { clearChildren, el, field, FieldIdMinter } from './dom.js';
import type { IrealbEditorState } from './state.js';

/** Callback signature used by the bar grid to delegate "user clicked
 * a bar cell" up to the editor adapter. The adapter opens the
 * popover (built in `popover.ts`), which on Save replaces the bar
 * via `(secIndex, barIndex, next)` and then triggers a full
 * re-render plus the user-edit notification. Threading the
 * callback through render avoids importing `popover.ts` here —
 * `render.ts` stays the pure-DOM half of the package. */
export type OpenBarPopover = (
  bar: Bar,
  anchor: HTMLElement,
  secIndex: number,
  barIndex: number,
) => void;

/** Mutators the renderer invokes for structural edits (#2365). The
 * editor adapter implements each one as a `state.song` mutation
 * followed by `renderNow()` + `fireUserEdit()`. Threading them as a
 * single object keeps `render`'s signature stable while letting the
 * adapter own the rebuild + notification cycle. */
export interface StructuralOps {
  /** Append a new section after the last one. The label dialog is
   * opened by the adapter; the new section starts with one default
   * bar so the user can immediately click to edit. */
  addSection(): void;
  /** Replace a section's label. */
  renameSection(secIndex: number, label: SectionLabel): void;
  /** Delete a section. The adapter invokes `confirmDeleteSection`
   * internally; returning `false` from that hook cancels the
   * operation before any AST mutation occurs. */
  deleteSection(secIndex: number): void;
  /** Move a section one position up (lower index). No-op at index 0. */
  moveSectionUp(secIndex: number): void;
  /** Move a section one position down (higher index). No-op at the
   * last section. */
  moveSectionDown(secIndex: number): void;
  /** Append a fresh bar to a section. */
  addBar(secIndex: number): void;
  /** Delete a bar. The renderer does not require a confirm; the AST
   * stores undo-equivalent state via the URL field that the host
   * can re-load. */
  deleteBar(secIndex: number, barIndex: number): void;
  /** Move a bar one position left within its section. No-op at
   * the first bar. */
  moveBarLeft(secIndex: number, barIndex: number): void;
  /** Move a bar one position right within its section. No-op at
   * the last bar. */
  moveBarRight(secIndex: number, barIndex: number): void;
}

/** Result returned by {@link render}. `dispose` removes every event
 * listener registered during this render pass; call before
 * re-rendering or before tearing the editor down. */
export interface RenderHandle {
  /** Disconnect every listener registered by this render pass. */
  dispose(): void;
}

/** Identifies a bar cell by its (sectionIndex, barIndex) pair. Used
 * by the roving-tabindex bookkeeping and the focus-restoration
 * helpers in `index.ts`. */
export interface ActiveBarRef {
  secIndex: number;
  barIndex: number;
}

/** Number of bar cells per visual row in the bar grid. The CSS layout
 * uses `grid-template-columns: repeat(4, ...)`, and the ARIA `role="grid"`
 * semantics added in #2368 reflect the same wrap so `aria-rowindex` /
 * `aria-colindex` agree with what a sighted user sees. Changing this
 * value MUST update `style.css` `.irealb-editor__row` in lockstep. */
export const BARS_PER_ROW = 4;

/** Build the form + bar grid into `root` from `state`. `onUserEdit`
 * fires after every successful user-initiated mutation;
 * `openBarPopover` fires when a user clicks a bar cell (the
 * adapter opens the bar-edit popover, #2364); `ops` exposes the
 * structural mutations the per-section / per-bar UI buttons drive
 * (#2365); `activeBar` controls which cell holds `tabindex="0"`
 * after this render pass — every other cell receives `tabindex="-1"`
 * per the W3C APG roving-tabindex pattern (#2368), so the entire
 * grid contributes one Tab stop instead of one per bar; `setActiveBar`
 * is invoked when the user focuses a different cell so the adapter
 * can persist the new active bar across re-renders. The adapter
 * owns the popover container, structural confirm dialogs, and the
 * post-mutation re-render + onUserEdit dispatch. */
export function render(
  root: HTMLElement,
  state: IrealbEditorState,
  onUserEdit: () => void,
  openBarPopover: OpenBarPopover,
  ops: StructuralOps,
  activeBar: ActiveBarRef | null,
  setActiveBar: (ref: ActiveBarRef) => void,
): RenderHandle {
  clearChildren(root);
  const cleanups: Array<() => void> = [];
  // Per-render ID minter so two coexisting editors in the same
  // document do not interleave field IDs. The minter resets on
  // every render pass (rebuild-on-demand model) — IDs are not
  // expected to be stable across renders.
  const minter = new FieldIdMinter();

  /** Subscribe to an event and remember how to unsubscribe. */
  const listen = <K extends keyof HTMLElementEventMap>(
    target: HTMLElement,
    type: K,
    handler: (ev: HTMLElementEventMap[K]) => void,
  ): void => {
    target.addEventListener(type, handler);
    cleanups.push(() => target.removeEventListener(type, handler));
  };

  // ---- Header (metadata form) -----------------------------------------------
  const header = el('div', { class: 'irealb-editor__header' });

  const titleInput = el('input', {
    attrs: { type: 'text', value: state.song.title },
    class: 'irealb-editor__input',
  });
  listen(titleInput, 'input', () => {
    state.song.title = titleInput.value;
    onUserEdit();
  });
  header.appendChild(field('Title', titleInput, minter));

  const composerInput = el('input', {
    attrs: { type: 'text', value: state.song.composer ?? '' },
    class: 'irealb-editor__input',
  });
  listen(composerInput, 'input', () => {
    const v = composerInput.value;
    state.song.composer = v === '' ? null : v;
    onUserEdit();
  });
  header.appendChild(field('Composer', composerInput, minter));

  const styleInput = el('input', {
    attrs: { type: 'text', value: state.song.style ?? '' },
    class: 'irealb-editor__input',
  });
  listen(styleInput, 'input', () => {
    const v = styleInput.value;
    state.song.style = v === '' ? null : v;
    onUserEdit();
  });
  header.appendChild(field('Style', styleInput, minter));

  // Key root: combined "letter + accidental" dropdown (12 enharmonic
  // names). Splitting note and accidental into two selects exposed a
  // double-update race in early prototypes (a user picking "A♭" via
  // letter→A then accidental→flat would briefly serialise as A
  // natural). One select makes the change atomic.
  const keyRootSelect = makeKeyRootSelect(state.song.key_signature.root);
  listen(keyRootSelect, 'change', () => {
    state.song.key_signature.root = decodeKeyRootValue(keyRootSelect.value);
    onUserEdit();
  });
  header.appendChild(field('Key root', keyRootSelect, minter));

  const keyModeSelect = makeKeyModeSelect(state.song.key_signature.mode);
  listen(keyModeSelect, 'change', () => {
    state.song.key_signature.mode = keyModeSelect.value as KeyMode;
    onUserEdit();
  });
  header.appendChild(field('Key mode', keyModeSelect, minter));

  const timeNumSelect = makeTimeNumeratorSelect(state.song.time_signature.numerator);
  listen(timeNumSelect, 'change', () => {
    state.song.time_signature.numerator = Number.parseInt(timeNumSelect.value, 10);
    onUserEdit();
  });
  header.appendChild(field('Time numerator', timeNumSelect, minter));

  const timeDenSelect = makeTimeDenominatorSelect(state.song.time_signature.denominator);
  listen(timeDenSelect, 'change', () => {
    state.song.time_signature.denominator = Number.parseInt(timeDenSelect.value, 10);
    onUserEdit();
  });
  header.appendChild(field('Time denominator', timeDenSelect, minter));

  const tempoInput = el('input', {
    attrs: {
      type: 'number',
      min: 0,
      max: 999,
      step: 1,
      // 0 represents "unset" in the form — serialised as `null` in
      // the AST so a chart with no tempo round-trips byte-equal.
      value: state.song.tempo ?? 0,
    },
    class: 'irealb-editor__input',
  });
  listen(tempoInput, 'input', () => {
    const n = Number.parseInt(tempoInput.value, 10);
    if (!Number.isFinite(n) || n < 0 || n > 999) {
      // Reject NaN / out-of-range values; `change` event will
      // re-fire with a valid integer when the user moves focus away.
      // Upper bound 999 matches the `max` HTML attribute and prevents
      // values the Rust serialiser rejects from silently breaking the
      // serialize/getValue cycle (cf. transpose guard `n < -11 || n > 11`).
      return;
    }
    state.song.tempo = n === 0 ? null : n;
    onUserEdit();
  });
  header.appendChild(field('Tempo (0 = unset)', tempoInput, minter));

  const transposeInput = el('input', {
    attrs: {
      type: 'number',
      min: -11,
      max: 11,
      step: 1,
      value: state.song.transpose,
    },
    class: 'irealb-editor__input',
  });
  listen(transposeInput, 'input', () => {
    const n = Number.parseInt(transposeInput.value, 10);
    if (!Number.isFinite(n) || n < -11 || n > 11) {
      // Out-of-range values are dropped; the iReal AST clamps to
      // `[-11, 11]` and a serialiser-side error would surface as a
      // missed onChange anyway.
      return;
    }
    state.song.transpose = n;
    onUserEdit();
  });
  header.appendChild(field('Transpose', transposeInput, minter));

  root.appendChild(header);

  // ---- Bar grid -------------------------------------------------------------
  const grid = el('div', { class: 'irealb-editor__grid' });
  const sectionsCount = state.song.sections.length;
  state.song.sections.forEach((section, secIndex) => {
    grid.appendChild(
      renderSection(
        section,
        secIndex,
        sectionsCount,
        openBarPopover,
        ops,
        listen,
        root,
        activeBar,
        setActiveBar,
      ),
    );
  });

  // "Add Section" trailer — always present so the user can append
  // to an empty chart too. Click → the adapter opens the section-
  // label dialog and then calls `ops.addSection`.
  const addSectionBtn = el('button', {
    class: 'irealb-editor__add-section',
    attrs: { type: 'button' },
    text: '+ Add section',
  });
  listen(addSectionBtn, 'click', () => {
    ops.addSection();
  });
  grid.appendChild(addSectionBtn);
  root.appendChild(grid);

  return {
    dispose() {
      for (const cleanup of cleanups) cleanup();
      cleanups.length = 0;
    },
  };
}

// ---------------------------------------------------------------------------
// Section / bar rendering
// ---------------------------------------------------------------------------

function renderSection(
  section: Section,
  secIndex: number,
  sectionsCount: number,
  openBarPopover: OpenBarPopover,
  ops: StructuralOps,
  listen: <K extends keyof HTMLElementEventMap>(
    target: HTMLElement,
    type: K,
    handler: (ev: HTMLElementEventMap[K]) => void,
  ) => void,
  root: HTMLElement,
  activeBar: ActiveBarRef | null,
  setActiveBar: (ref: ActiveBarRef) => void,
): HTMLElement {
  const wrapper = el('div', {
    class: 'irealb-editor__section',
    attrs: { 'data-section-index': String(secIndex) },
  });

  // Section header: label + per-section action buttons (rename,
  // delete, move up/down). The header sits inline with the label so
  // the actions stay visually attached to their target section.
  const headerRow = el('div', { class: 'irealb-editor__section-header' });
  const heading = el('h3', {
    class: 'irealb-editor__section-label',
    text: formatSectionLabel(section.label),
  });
  headerRow.appendChild(heading);

  const renameBtn = el('button', {
    class: 'irealb-editor__section-action',
    attrs: { type: 'button', 'aria-label': 'Rename section' },
    text: '✎',
  });
  listen(renameBtn, 'click', () => {
    ops.renameSection(secIndex, section.label);
  });
  headerRow.appendChild(renameBtn);

  const upBtn = el('button', {
    class: 'irealb-editor__section-action',
    attrs: { type: 'button', 'aria-label': 'Move section up' },
    text: '↑',
  });
  if (secIndex === 0) upBtn.setAttribute('disabled', '');
  listen(upBtn, 'click', () => {
    ops.moveSectionUp(secIndex);
  });
  headerRow.appendChild(upBtn);

  const downBtn = el('button', {
    class: 'irealb-editor__section-action',
    attrs: { type: 'button', 'aria-label': 'Move section down' },
    text: '↓',
  });
  if (secIndex === sectionsCount - 1) downBtn.setAttribute('disabled', '');
  listen(downBtn, 'click', () => {
    ops.moveSectionDown(secIndex);
  });
  headerRow.appendChild(downBtn);

  const deleteSectionBtn = el('button', {
    class: 'irealb-editor__section-action irealb-editor__section-action--danger',
    attrs: { type: 'button', 'aria-label': 'Delete section' },
    text: '×',
  });
  listen(deleteSectionBtn, 'click', () => {
    ops.deleteSection(secIndex);
  });
  headerRow.appendChild(deleteSectionBtn);

  wrapper.appendChild(headerRow);

  // 4-bars-per-line layout. Bars are grouped into `role="row"`
  // containers so the grid's ARIA semantics (`role="grid"` /
  // `aria-rowcount` / `aria-colcount` / `aria-rowindex` /
  // `aria-colindex`) match the visual wrap a sighted user sees.
  // The CSS layout moves from the parent (`.irealb-editor__bars`)
  // down to each row (`.irealb-editor__row`) so empty trailing
  // cells in the last row do not stretch the row's last bar.
  const barsCount = section.bars.length;
  // `rowCount` matches the number of `role="row"` children we
  // actually render — including 0 for an empty section. Reporting
  // a higher row count would diverge from the accessibility tree
  // (ARIA 1.2: `aria-rowcount` SHOULD agree with the rendered row
  // descendants). Screen-reader verbalisation of "0 rows" is
  // strictly correct for an empty grid; the user opens the
  // structural "+ Add bar" trailer (which is sibling to the grid)
  // to populate the first row.
  const rowCount = Math.ceil(barsCount / BARS_PER_ROW);
  const grid = el('div', {
    class: 'irealb-editor__bars',
    attrs: {
      role: 'grid',
      'aria-rowcount': String(rowCount),
      'aria-colcount': String(BARS_PER_ROW),
      'aria-label': `Bars in section ${formatSectionLabel(section.label)}`,
    },
  });

  for (let rowIdx = 0; rowIdx < rowCount; rowIdx += 1) {
    const rowEl = el('div', {
      class: 'irealb-editor__row',
      attrs: {
        role: 'row',
        // 1-based per ARIA spec.
        'aria-rowindex': String(rowIdx + 1),
      },
    });
    const startBar = rowIdx * BARS_PER_ROW;
    const endBar = Math.min(startBar + BARS_PER_ROW, barsCount);
    for (let barIndex = startBar; barIndex < endBar; barIndex += 1) {
      const bar = section.bars[barIndex];
      if (!bar) continue;
      rowEl.appendChild(
        renderBar(
          bar,
          secIndex,
          barIndex,
          barsCount,
          openBarPopover,
          ops,
          listen,
          root,
          activeBar,
          setActiveBar,
        ),
      );
    }
    grid.appendChild(rowEl);
  }
  wrapper.appendChild(grid);

  // Append-bar trailer.
  const addBarBtn = el('button', {
    class: 'irealb-editor__add-bar',
    attrs: { type: 'button' },
    text: '+ Add bar',
  });
  listen(addBarBtn, 'click', () => {
    ops.addBar(secIndex);
  });
  wrapper.appendChild(addBarBtn);

  return wrapper;
}

function renderBar(
  bar: Bar,
  secIndex: number,
  barIndex: number,
  barsCount: number,
  openBarPopover: OpenBarPopover,
  ops: StructuralOps,
  listen: <K extends keyof HTMLElementEventMap>(
    target: HTMLElement,
    type: K,
    handler: (ev: HTMLElementEventMap[K]) => void,
  ) => void,
  root: HTMLElement,
  activeBar: ActiveBarRef | null,
  setActiveBar: (ref: ActiveBarRef) => void,
): HTMLElement {
  const colIndex = barIndex % BARS_PER_ROW;
  const wrapper = el('div', {
    class: 'irealb-editor__bar-wrapper',
    attrs: {
      'data-bar-index': String(barIndex),
      role: 'gridcell',
      // 1-based per ARIA spec, matches the row's `aria-rowindex`
      // shape so a screen reader announces consistent indices.
      'aria-colindex': String(colIndex + 1),
    },
  });

  const text = bar.chords.map((c) => formatChord(c.chord)).join(' ');
  // Roving tabindex (#2368) — only the active bar receives
  // `tabindex="0"`; every other cell is `tabindex="-1"` so the
  // entire grid contributes a single Tab stop. Per the W3C APG
  // grid pattern, Arrow / Home / End cycle focus inside the grid;
  // Tab moves to the next interactive element after the grid.
  const isActiveBar =
    activeBar !== null &&
    activeBar.secIndex === secIndex &&
    activeBar.barIndex === barIndex;
  // `<button type="button">` so the cell announces as a button to
  // screen readers and so Enter / Space activation works without
  // explicit keyboard handlers.
  const meter = bar.time_signature
    ? `${bar.time_signature.numerator}/${bar.time_signature.denominator}`
    : '';
  const meterName = meter === '' ? '' : ` (${meter})`;
  const cell = el('button', {
    class: 'irealb-editor__bar',
    attrs: {
      type: 'button',
      // Accessible name includes the rendered chord text so
      // screen-reader users hear which bar they are on, not just
      // its index. An empty bar (no chords) keeps the plain
      // "Edit bar N" form so the announcement stays tight.
      // Sister-site `<IrealBarGrid>` in
      // `packages/react/src/ireal-editor-bar-grid.tsx` carries
      // the matching label shape — change both in lockstep.
      'aria-label':
        text === ''
          ? `Edit bar ${barIndex + 1}${meterName}`
          : `Edit bar ${barIndex + 1}${meterName}: ${text}`,
      tabindex: isActiveBar ? '0' : '-1',
    },
    text: text || ' ', // U+00A0 keeps empty cells height-stable.
  });
  if (meter !== '') {
    cell.prepend(el('span', { class: 'irealb-editor__bar-meter', text: meter }));
  }
  listen(cell, 'click', () => {
    openBarPopover(bar, cell, secIndex, barIndex);
  });
  // Track focus to keep the roving-tabindex active ref in sync.
  // Persisting via the adapter (rather than mutating sibling
  // `tabindex` attributes here) means a re-render driven by a
  // structural op keeps the right cell focusable, even though the
  // DOM nodes themselves are rebuilt.
  listen(cell, 'focus', () => {
    setActiveBar({ secIndex, barIndex });
  });
  // Keyboard shortcuts for the focused bar cell:
  //   Arrow{Left,Right,Up,Down}    → roving navigation within section (#2368)
  //   Home / End                   → first / last bar of the section (#2368)
  //   Enter / Space                → open popover (default <button> activation)
  //   Delete / Backspace           → remove the bar (#2376)
  //   Alt+ArrowLeft / ArrowRight   → reorder within the section (#2376)
  // Behaviour mirrors the per-bar `×` / `←` / `→` UI buttons. The
  // delete shortcut intentionally has no confirmation prompt — the
  // UI `×` button is also unconfirmed, and an asymmetric path would
  // surprise keyboard users.
  listen(cell, 'keydown', (ev) => {
    handleBarCellKeydown(ev, secIndex, barIndex, barsCount, ops, root);
  });
  wrapper.appendChild(cell);

  const actions = el('div', { class: 'irealb-editor__bar-actions' });

  const leftBtn = el('button', {
    class: 'irealb-editor__bar-action',
    attrs: { type: 'button', 'aria-label': 'Move bar left' },
    text: '←',
  });
  if (barIndex === 0) leftBtn.setAttribute('disabled', '');
  listen(leftBtn, 'click', () => {
    ops.moveBarLeft(secIndex, barIndex);
  });
  actions.appendChild(leftBtn);

  const rightBtn = el('button', {
    class: 'irealb-editor__bar-action',
    attrs: { type: 'button', 'aria-label': 'Move bar right' },
    text: '→',
  });
  if (barIndex === barsCount - 1) rightBtn.setAttribute('disabled', '');
  listen(rightBtn, 'click', () => {
    ops.moveBarRight(secIndex, barIndex);
  });
  actions.appendChild(rightBtn);

  const deleteBtn = el('button', {
    class: 'irealb-editor__bar-action irealb-editor__bar-action--danger',
    attrs: { type: 'button', 'aria-label': 'Delete bar' },
    text: '×',
  });
  listen(deleteBtn, 'click', () => {
    ops.deleteBar(secIndex, barIndex);
  });
  actions.appendChild(deleteBtn);

  wrapper.appendChild(actions);
  return wrapper;
}

/** Bar-cell `keydown` handler (#2376). Dispatches to the structural
 * ops object, then re-focuses the freshly-rendered bar cell so a
 * keyboard user can repeat the shortcut without re-grabbing focus.
 *
 * The structural ops in `index.ts` already restore focus — but they
 * target the action buttons (`Move bar left/right`, `Delete bar`),
 * which is the right behaviour for a click on those buttons but not
 * for a keyboard user who was driving the cell directly. We let the
 * op fire first, then override focus to land back on the bar cell
 * (or, on delete, the next-sibling cell or the section's
 * "+ Add bar" trailer if the section was emptied).
 *
 * Modifier-key gating: shortcuts only fire with the documented
 * modifier set (`Alt` for arrow keys, no modifier for Delete /
 * Backspace). Combinations such as `Ctrl+Backspace`, `Meta+Delete`,
 * or `Alt+Shift+ArrowLeft` are left to the platform / browser so we
 * do not silently shadow OS-level bindings (e.g. text-editor
 * jump-by-word selection that some screen readers map onto bar
 * cells via assistive overlays). */
function handleBarCellKeydown(
  ev: KeyboardEvent,
  secIndex: number,
  barIndex: number,
  barsCount: number,
  ops: StructuralOps,
  root: HTMLElement,
): void {
  // Defense in depth against a focus-trap regression in popover.ts.
  // The bar popover is a W3C APG modal dialog whose focus trap
  // structurally prevents `keydown` from reaching this handler while
  // the dialog is open — a real browser cannot focus a bar cell at
  // that point. A `dispatchEvent` from a test (or, more worryingly,
  // a future assistive-tech overlay that synthesises events without
  // honouring the focus trap) can bypass the trap; bailing on an
  // active popover keeps destructive shortcuts off the cell while a
  // modal owns the user's input.
  //
  // Walk up to the editor root because the popover is mounted under
  // the editor's `element` (one level above `root`, which is a
  // dedicated grid sub-container as of #2368) — querying within
  // `root` alone would miss the popover.
  const editorRoot = root.closest<HTMLElement>('.irealb-editor') ?? root;
  if (editorRoot.querySelector('.irealb-editor__popover') !== null) return;

  // Reject any modifier combination outside the two we recognise.
  // `ctrlKey` / `metaKey` are always disqualifying; `shiftKey` is
  // disqualifying in combination with `altKey` (see rationale above).
  if (ev.ctrlKey || ev.metaKey) return;

  if (ev.altKey && !ev.shiftKey) {
    if (ev.key === 'ArrowLeft') {
      ev.preventDefault();
      if (barIndex === 0) return; // bounded no-op at the first bar
      ops.moveBarLeft(secIndex, barIndex);
      focusBarCell(root, secIndex, barIndex - 1);
      return;
    }
    if (ev.key === 'ArrowRight') {
      ev.preventDefault();
      if (barIndex === barsCount - 1) return; // bounded no-op at the last bar
      ops.moveBarRight(secIndex, barIndex);
      focusBarCell(root, secIndex, barIndex + 1);
      return;
    }
    return;
  }

  // Roving navigation (#2368). All four arrows + Home + End move
  // focus *within the current section's grid*; navigation does not
  // cross section boundaries. The W3C APG grid pattern says Up /
  // Down should move by row — with `BARS_PER_ROW` cells per row,
  // Up subtracts 4 from `barIndex` and Down adds 4. Home jumps to
  // the first bar of the section, End to the last.
  if (!ev.altKey && !ev.shiftKey) {
    let nextBarIndex: number | null = null;
    switch (ev.key) {
      case 'ArrowLeft':
        if (barIndex > 0) nextBarIndex = barIndex - 1;
        break;
      case 'ArrowRight':
        if (barIndex < barsCount - 1) nextBarIndex = barIndex + 1;
        break;
      case 'ArrowUp':
        if (barIndex - BARS_PER_ROW >= 0) nextBarIndex = barIndex - BARS_PER_ROW;
        break;
      case 'ArrowDown':
        if (barIndex + BARS_PER_ROW < barsCount) {
          nextBarIndex = barIndex + BARS_PER_ROW;
        }
        break;
      case 'Home':
        if (barIndex !== 0) nextBarIndex = 0;
        break;
      case 'End':
        if (barIndex !== barsCount - 1) nextBarIndex = barsCount - 1;
        break;
    }
    if (nextBarIndex !== null) {
      ev.preventDefault();
      focusBarCell(root, secIndex, nextBarIndex);
      return;
    }
  }

  if (!ev.altKey && !ev.shiftKey && (ev.key === 'Delete' || ev.key === 'Backspace')) {
    ev.preventDefault();
    ops.deleteBar(secIndex, barIndex);
    // Restore focus on the post-delete grid. The structural op has
    // already pointed focus at the next-sibling Delete button; we
    // override it with the matching bar cell (or the section's
    // "+ Add bar" trailer if the section is now empty) so a
    // keyboard user can keep deleting from the same focus context.
    const sectionEl = root.querySelector<HTMLElement>(
      `.irealb-editor__section[data-section-index="${secIndex}"]`,
    );
    if (sectionEl === null) return;
    // `cells` ordering tracks `barIndex` because `renderBar` appends
    // bars in order and `querySelectorAll` returns nodes in document
    // order. A future drag-reorder or virtualised grid would need to
    // re-establish this invariant before re-using this lookup.
    const cells = sectionEl.querySelectorAll<HTMLButtonElement>('.irealb-editor__bar');
    if (cells.length === 0) {
      sectionEl.querySelector<HTMLButtonElement>('.irealb-editor__add-bar')?.focus();
      return;
    }
    const nextIndex = Math.min(barIndex, cells.length - 1);
    cells[nextIndex]?.focus();
  }
}

function focusBarCell(root: HTMLElement, secIndex: number, barIndex: number): void {
  // Selectors are scoped to `.irealb-editor__section` /
  // `.irealb-editor__bar-wrapper` so a host that wraps the editor in
  // a container that re-uses `data-section-index` / `data-bar-index`
  // (e.g. an outer "song book" widget) does not match those foreign
  // nodes and steal focus.
  root
    .querySelector<HTMLButtonElement>(
      `.irealb-editor__section[data-section-index="${secIndex}"] ` +
        `.irealb-editor__bar-wrapper[data-bar-index="${barIndex}"] ` +
        `.irealb-editor__bar`,
    )
    ?.focus();
}

function formatSectionLabel(label: SectionLabel): string {
  switch (label.kind) {
    case 'letter':
      return label.value;
    case 'verse':
      return 'Verse';
    case 'intro':
      return 'Intro';
    case 'custom':
      return label.value;
  }
}

function formatChord(chord: Chord): string {
  const root = formatChordRoot(chord.root);
  const quality = formatChordQuality(chord.quality);
  const bass = chord.bass !== null ? `/${formatChordRoot(chord.bass)}` : '';
  return `${root}${quality}${bass}`;
}

function formatChordRoot(root: ChordRoot): string {
  return `${root.note}${formatAccidental(root.accidental)}`;
}

function formatAccidental(a: Accidental): string {
  switch (a) {
    case 'natural':
      return '';
    case 'sharp':
      return '♯'; // ♯
    case 'flat':
      return '♭'; // ♭
  }
}

function formatChordQuality(q: ChordQuality): string {
  switch (q.kind) {
    case 'major':
      return '';
    case 'minor':
      return 'm';
    case 'diminished':
      return 'dim';
    case 'augmented':
      return 'aug';
    case 'major7':
      return 'maj7';
    case 'minor7':
      return 'm7';
    case 'dominant7':
      return '7';
    case 'half_diminished':
      // `m7♭5` mirrors `crates/render-ireal/src/chord_typography.rs`
      // (HalfDiminished arm) — the iReal Pro convention. Keep both
      // sites in lockstep so the bar-grid editor and the SVG
      // renderer present the same glyph for the same AST.
      return 'm7♭5';
    case 'diminished7':
      return 'dim7';
    case 'suspended2':
      return 'sus2';
    case 'suspended4':
      return 'sus4';
    case 'custom':
      return q.value;
  }
}

// ---------------------------------------------------------------------------
// Form helpers — key / time / mode dropdowns
// ---------------------------------------------------------------------------

/** Encoded form value for a (note, accidental) pair: `"C-natural"`,
 * `"C-sharp"`, `"D-flat"`, etc. The hyphen is unambiguous (note
 * letters are A..G, accidentals are flat/natural/sharp). */
function encodeKeyRootValue(root: ChordRoot): string {
  return `${root.note}-${root.accidental}`;
}

function decodeKeyRootValue(v: string): ChordRoot {
  const [note, accidental] = v.split('-');
  if (
    !note ||
    note.length !== 1 ||
    note < 'A' ||
    note > 'G' ||
    (accidental !== 'natural' && accidental !== 'sharp' && accidental !== 'flat')
  ) {
    // The dropdown is the only producer of values reaching this
    // function; an unrecognised value means a contract violation
    // (e.g. a future refactor that introduces a free-text root
    // input without updating this site). Throw so the bug is
    // surfaced rather than silently coerced into C natural.
    throw new Error(`decodeKeyRootValue: invalid value: ${v}`);
  }
  return { note, accidental };
}

const KEY_ROOT_OPTIONS: ReadonlyArray<{ value: string; label: string }> = (() => {
  const out: Array<{ value: string; label: string }> = [];
  for (const note of ['C', 'D', 'E', 'F', 'G', 'A', 'B'] as const) {
    for (const accidental of ['natural', 'sharp', 'flat'] as const) {
      const value = `${note}-${accidental}`;
      const sym = accidental === 'sharp' ? '♯' : accidental === 'flat' ? '♭' : '';
      out.push({ value, label: `${note}${sym}` });
    }
  }
  return out;
})();

function makeKeyRootSelect(current: ChordRoot): HTMLSelectElement {
  return makeSelect(
    KEY_ROOT_OPTIONS.map((o) => ({ value: o.value, label: o.label })),
    encodeKeyRootValue(current),
  );
}

function makeKeyModeSelect(current: KeyMode): HTMLSelectElement {
  return makeSelect(
    [
      { value: 'major', label: 'Major' },
      { value: 'minor', label: 'Minor' },
    ],
    current,
  );
}

function makeTimeNumeratorSelect(current: number): HTMLSelectElement {
  // Numerator range matches `chordsketch_ireal::TimeSignature::new`:
  // `1..=12`. The Rust validator rejects 0 / >12, so the dropdown
  // never offers them.
  const opts = [];
  for (let n = 1; n <= 12; n += 1) {
    opts.push({ value: String(n), label: String(n) });
  }
  return makeSelect(opts, String(current));
}

function makeTimeDenominatorSelect(current: number): HTMLSelectElement {
  // Denominator allow-list matches `chordsketch_ireal::TimeSignature::new`:
  // `2 | 4 | 8`. `1` and `16` are rejected by the validator.
  return makeSelect(
    [
      { value: '2', label: '2' },
      { value: '4', label: '4' },
      { value: '8', label: '8' },
    ],
    String(current),
  );
}

function makeSelect(
  options: ReadonlyArray<{ value: string; label: string }>,
  current: string,
): HTMLSelectElement {
  const select = el('select', { class: 'irealb-editor__select' });
  let matched = false;
  for (const o of options) {
    const opt = el('option', { attrs: { value: o.value }, text: o.label });
    if (o.value === current) {
      opt.selected = true;
      matched = true;
    }
    select.appendChild(opt);
  }
  if (!matched && options.length > 0) {
    // Selected value is not in the option list (e.g. an unusual
    // imported value the dropdown does not enumerate). Force the
    // first option visually so the form does not show a blank
    // selection — the AST keeps its actual value until the user
    // explicitly picks one. Returning here matches what `<select>`
    // does by default in most browsers but pins the behaviour
    // across jsdom + headless test runs.
    select.selectedIndex = 0;
  }
  return select;
}
