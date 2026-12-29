import type { IrealDocument } from '../src/ast.js';

/** What `parseIrealb` returns for a URL holding the one chart `songJson`. */
export function documentJson(songJson: string): string {
  return `{"formatVersion":1,"name":null,"songs":[${songJson}]}`;
}

/** The first chart of a document passed to `serializeIrealb`, as JSON. */
export function chartJson(input: string): string {
  return JSON.stringify((JSON.parse(input) as IrealDocument).songs[0]);
}
