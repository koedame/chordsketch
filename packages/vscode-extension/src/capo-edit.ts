/**
 * Local copy of the `readCapo` / `setCapoInSource` helpers that
 * `@chordsketch/react` exports from `chord-source-edit.ts`.
 *
 * The WebView preview uses `<ChordProPreview toolbar="performance">`,
 * whose `<Capo>` group writes back through `onSourceChange` after
 * recomputing the source via `setCapoInSource`. The WebView posts a
 * `{ type: 'edit-capo', capo: N }` message to the extension host
 * (see `WebviewToExt` in `preview.ts`); the host then applies a
 * `WorkspaceEdit` against the live `TextDocument` so the persisted
 * `.chordpro` file gets the `{capo: N}` directive update too.
 *
 * Why a local copy instead of `import { setCapoInSource } from
 * '@chordsketch/react'`? The React package ships as one bundled
 * `dist/index.js` containing every component + CodeMirror dep —
 * tree-shaking a pre-bundled file from a Node host pulls hundreds
 * of KB of dead JSX into the extension. The helpers themselves are
 * small pure string helpers, so duplicating them is
 * cheaper than re-architecting the React package's exports.
 *
 * Fix-propagation contract: every behavioural change to
 * `setCapoInSource` / `readCapo` in
 * `packages/react/src/chord-source-edit.ts` MUST land in this file
 * in the same PR. The sister-site test at `capo-edit.test.ts`
 * exists to catch drift if the duplication ever falls out of sync.
 */

/** Minimum capo fret position. Mirrors `CAPO_MIN` in `@chordsketch/react`. */
export const CAPO_MIN = 0;
/** Maximum capo fret position. Mirrors `CAPO_MAX` in `@chordsketch/react`. */
export const CAPO_MAX = 12;

// The capo helpers read directives the way the core parser does,
// so that what they report and rewrite is what the preview renders:
// a directive is a `{…}` group at the start of a line (or following
// another directive there), and the body of a tab, grid or delegate
// section is plain text. The parser's AST carries no line positions,
// which is why the source is scanned here.
const VERBATIM_START_RE =
  /^(?:start_of_(tab|grid|abc|ly|svg|textblock|musicxml)|so([tg]))(?:-[^-]+)?$/;

/** A directive in the source: its 0-indexed line and the span of `{…}`. */
interface SourceDirective {
  line: number;
  start: number;
  end: number;
  /** Lower-cased; for `{meta: KEY VALUE}` this is `KEY`. */
  name: string;
  /** The suffix that limits the directive, `piano` in `{capo-piano: 2}`. */
  selector: string | null;
  value: string | null;
}

/** The end of the `{…}` group that opens at `start`, or -1 when none does. */
function directiveEnd(text: string, start: number): number {
  if (text[start] !== '{') return -1;
  for (let i = start + 1; i < text.length; i++) {
    if (text[i] === '\\') i++;
    else if (text[i] === '}') return i + 1;
  }
  return -1;
}

function sourceDirectives(source: string): SourceDirective[] {
  const found: SourceDirective[] = [];
  let verbatim: string | null = null;
  source.split('\n').forEach((text, line) => {
    let start = line === 0 && text.startsWith('\uFEFF') ? 1 : 0;
    for (;;) {
      const end = directiveEnd(text, start);
      if (end === -1) return;
      const inner = text.slice(start + 1, end - 1);
      const colon = inner.indexOf(':');
      let name = (colon === -1 ? inner : inner.slice(0, colon)).trim().toLowerCase();
      let value = colon === -1 ? null : inner.slice(colon + 1).trim();

      if (verbatim !== null) {
        const short = verbatim === 'tab' ? 'eot' : verbatim === 'grid' ? 'eog' : null;
        if (name !== `end_of_${verbatim}` && name !== short) return;
        verbatim = null;
      }

      // The colon-less attribute form, `{capo 2}`.
      const space = name.search(/\s/);
      if (space !== -1) {
        value ??= (colon === -1 ? inner.trim() : name).slice(space).trim();
        name = name.slice(0, space);
      }

      const section = VERBATIM_START_RE.exec(name);
      if (section !== null) {
        verbatim = section[1] ?? (section[2] === 't' ? 'tab' : 'grid');
      }

      const selected = /^(capo|meta)-([^-]+)$/.exec(name);
      const selector = selected?.[2] ?? null;
      name = selected?.[1] ?? name;

      if (name === 'meta' && value !== null) {
        const gap = value.search(/\s/);
        name = (gap === -1 ? value : value.slice(0, gap)).toLowerCase();
        value = gap === -1 ? null : value.slice(gap).trim();
      }

      found.push({ line, start, end, name, selector, value });
      start = end;
    }
  });
  return found;
}

const DEFAULT_INSTRUMENT = 'guitar';

/** Whether the core applies a directive with `selector` for the default instrument. */
function isSelected(selector: string | null): boolean {
  if (selector === null) return true;
  return selector.endsWith('!')
    ? selector !== `${DEFAULT_INSTRUMENT}!`
    : selector === DEFAULT_INSTRUMENT;
}

/** The `{capo}` directives that set a value; the last one takes effect. */
function capoDirectives(directives: readonly SourceDirective[]): SourceDirective[] {
  return directives.filter((d) => d.name === 'capo' && d.value !== null && isSelected(d.selector));
}

/** The effective `{capo}` value as written, or `null` when it is not a
 * non-negative integer (or there is no directive). */
function writtenCapo(source: string): number | null {
  const capos = capoDirectives(sourceDirectives(source));
  const value = capos[capos.length - 1]?.value;
  return value != null && /^\+?\d+$/.test(value) ? Number(value) : null;
}

const CAPO_ANCHOR_RE = /^(\{(?:title|subtitle|artist|key|tempo|time)[^}]*\}\s*\n)+/i;

function clampInt(n: number, min: number, max: number): number {
  if (Number.isNaN(n)) return min;
  if (n < min) return min;
  if (n > max) return max;
  return n;
}

export function readCapo(source: string): number {
  const n = writtenCapo(source);
  return n === null ? CAPO_MIN : clampInt(n, CAPO_MIN, CAPO_MAX);
}

export function setCapoInSource(source: string, capo: number): string {
  const clamped = clampInt(Math.trunc(capo), CAPO_MIN, CAPO_MAX);
  const directives = sourceDirectives(source);
  const capos = capoDirectives(directives);
  const effective = capos[capos.length - 1];
  if (effective !== undefined) {
    const lines = source.split('\n');
    if (clamped !== CAPO_MIN) {
      const text = lines[effective.line]!;
      const name = effective.selector === null ? 'capo' : `capo-${effective.selector}`;
      lines[effective.line] =
        `${text.slice(0, effective.start)}{${name}: ${clamped}}${text.slice(effective.end)}`;
    } else {
      // Removing only the last one would bring an earlier one into effect.
      let songStart = 0;
      directives.slice(0, directives.indexOf(effective)).forEach((d, i) => {
        if (d.name === 'new_song' || d.name === 'ns') songStart = i;
      });
      const first = directives[songStart]!;
      for (const capo of capos.slice(capos.findIndex((c) => c.line >= first.line)).reverse()) {
        const text = lines[capo.line]!;
        const rest = text.slice(0, capo.start) + text.slice(capo.end);
        if (rest.trim() === '') lines.splice(capo.line, 1);
        else lines[capo.line] = rest;
      }
    }
    return lines.join('\n');
  }
  if (clamped === CAPO_MIN) return source;
  const directive = `{capo: ${clamped}}\n`;
  const anchor = source.match(CAPO_ANCHOR_RE);
  if (anchor) {
    const idx = (anchor.index ?? 0) + anchor[0].length;
    return `${source.slice(0, idx)}${directive}${source.slice(idx)}`;
  }
  return `${directive}${source}`;
}

/**
 * The smallest run of whole lines that turns `before` into `after`: the
 * character offsets to replace in `before`, and the replacement text.
 */
export function changedLines(
  before: string,
  after: string,
): { start: number; end: number; text: string } {
  const from = before.split(/(?<=\n)/);
  const to = after.split(/(?<=\n)/);
  const shorter = Math.min(from.length, to.length);
  let head = 0;
  while (head < shorter && from[head] === to[head]) head += 1;
  let tail = 0;
  while (tail < shorter - head && from[from.length - 1 - tail] === to[to.length - 1 - tail]) {
    tail += 1;
  }
  const start = from.slice(0, head).join('').length;
  return {
    start,
    end: before.length - from.slice(from.length - tail).join('').length,
    text: to.slice(head, to.length - tail).join(''),
  };
}
