import type { IrealDocument, IrealSong } from '../src/ireal-ast';

/** The document holding one chart. */
export function chartOf(song: IrealSong): IrealDocument {
  return { formatVersion: 1, name: null, songs: [song] };
}

/** What `parseIrealb` returns for a URL holding one chart. */
export function documentOf(song: IrealSong): string {
  return JSON.stringify(chartOf(song));
}

/** The chart of a document passed to `serializeIrealb`. */
export function songOf(json: string): IrealSong {
  return (JSON.parse(json) as IrealDocument).songs[0]!;
}
