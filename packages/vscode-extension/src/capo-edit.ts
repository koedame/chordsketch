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
const SECTION_START_RE = /^(?:start_of_.+|so[cvbtg])$/;
const SECTION_END_RE = /^(?:end_of_.+|eo[cvbtg])$/;
const SINGLE_VALUE_METADATA =
  'title|t|album|year|capo|sorttitle|sortartist|copyright|duration'.split('|');
const METADATA = [
  ...SINGLE_VALUE_METADATA,
  ...'subtitle|st|artist|composer|lyricist|key|tempo|time|arranger|tag'.split('|'),
];
const SELECTOR_RE = new RegExp(
  `^(meta|${METADATA.join('|')}|(?:start|end)_of_.+|[se]o[cvbtg])-([^-]+)$`,
);

/** A directive in the source: its 0-indexed line and the span of `{…}`. */
interface SourceDirective {
  line: number;
  start: number;
  end: number;
  /** Lower-cased; for `{meta: KEY VALUE}` this is `KEY`. */
  name: string;
  isMeta: boolean;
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

      const selected = SELECTOR_RE.exec(name);
      const selector = selected?.[2] ?? null;
      name = selected?.[1] ?? name;

      const isMeta = name === 'meta';
      if (isMeta && value !== null) {
        const gap = value.search(/\s/);
        name = (gap === -1 ? value : value.slice(0, gap)).toLowerCase();
        value = gap === -1 ? null : value.slice(gap).trim();
      }

      found.push({ line, start, end, name, isMeta, selector, value });
      start = end;
    }
  });
  return found;
}

/** `{new_song}` / `{ns}`, matched the way the core splits a source into songs. */
const NEW_SONG_RE = /^\{\s*(?:new_song|ns)\s*(?::.*)?\}$/i;

/** The text of each song of `source` and the 1-indexed line it starts on. */
function sourceSongs(source: string): { text: string; firstLine: number }[] {
  const lines = source.split('\n');
  const songs: { text: string; firstLine: number }[] = [];
  let start = 0;
  lines.forEach((line, i) => {
    if (!NEW_SONG_RE.test(line.trim())) return;
    songs.push({ text: lines.slice(start, i).join('\n'), firstLine: start + 1 });
    start = i + 1;
  });
  songs.push({ text: lines.slice(start).join('\n'), firstLine: start + 1 });
  return songs;
}

const DEFAULT_INSTRUMENT = 'guitar';

interface SelectedDirective extends SourceDirective {
  applies: boolean;
  dependsOnSelector: boolean;
}

function songInstrument(song: readonly SourceDirective[]): string {
  const named = song.filter(
    (d) => d.name === '+config.instrument.type' && !d.isMeta && d.value !== null,
  );
  const value = named[named.length - 1]?.value ?? '';
  return value.replace(/^(["'])(.*)\1$/, '$2').trim().toLowerCase() || DEFAULT_INSTRUMENT;
}

function isTrue(value: string | undefined): boolean {
  return value !== undefined && !/^(?:0|false|null|no|none|off)?$/i.test(value.trim());
}

/** Which directives of one song apply, decided as the core's
 * `SelectorContext::filter_song` (`crates/chordpro/src/selector.rs`) does. */
function resolveSelectors(song: readonly SourceDirective[]): SelectedDirective[] {
  const instrument = songInstrument(song);
  const metadata = new Map<string, string>();
  let ignoredDepth = 0;
  let selectorDepth = 0;
  return song.map((d) => {
    const selected = d.selector?.replace(/!$/, '') ?? null;
    const applies =
      ignoredDepth === 0 &&
      (selected === null ||
        (selected === instrument || isTrue(metadata.get(selected))) !== d.selector!.endsWith('!'));
    const dependsOnSelector = selectorDepth > 0 || selected !== null;
    if (!d.isMeta && SECTION_START_RE.test(d.name)) {
      if (!applies) ignoredDepth += 1;
      if (dependsOnSelector) selectorDepth += 1;
    } else if (!d.isMeta && SECTION_END_RE.test(d.name)) {
      if (ignoredDepth > 0) ignoredDepth -= 1;
      if (selectorDepth > 0) selectorDepth -= 1;
    }
    if (applies && d.value !== null && (d.isMeta || METADATA.includes(d.name))) {
      const item = d.name === 't' ? 'title' : d.name === 'st' ? 'subtitle' : d.name;
      if (SINGLE_VALUE_METADATA.includes(d.name) || !metadata.has(item)) {
        metadata.set(item, d.value);
      }
    }
    return { ...d, applies, dependsOnSelector };
  });
}

function directivesBySong(source: string): SelectedDirective[][] {
  return sourceSongs(source).map(({ text, firstLine }) =>
    resolveSelectors(sourceDirectives(text)).map((d) => ({ ...d, line: d.line + firstLine - 1 })),
  );
}

/** The `{capo}` directives that apply in the last song that has one; the
 * last of them takes effect. */
function appliedCapos(source: string): SelectedDirective[] {
  const songs = directivesBySong(source).map((song) =>
    song.filter((d) => d.name === 'capo' && d.value !== null && d.applies),
  );
  return songs.filter((capos) => capos.length > 0).pop() ?? [];
}

/** The effective `{capo}` value as written, or `null` when it is not a
 * non-negative integer (or there is no directive). */
function writtenCapo(source: string): number | null {
  const capos = appliedCapos(source);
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
  const capos = appliedCapos(source);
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
      for (const capo of capos.reverse()) {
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
