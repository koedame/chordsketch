import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import type { Plugin } from 'vite';

const NPM_SECTION = '\n## npm packages bundled';
const USED_BY = 'Used by: ';

export function listedNpmPackages(thirdPartyLicenses: string): Set<string> {
  const start = thirdPartyLicenses.indexOf(NPM_SECTION);
  if (start === -1) return new Set();
  return new Set(
    thirdPartyLicenses
      .slice(start)
      .split('\n')
      .filter((line) => line.startsWith(USED_BY))
      .flatMap((line) => line.slice(USED_BY.length).split(', '))
      .map((nameAndVersion) => nameAndVersion.slice(0, nameAndVersion.lastIndexOf(' '))),
  );
}

export function unlistedNpmPackages(moduleIds: string[], listed: Set<string>): string[] {
  const names = moduleIds.flatMap((id) => {
    const path = id.split('?')[0];
    const at = path.lastIndexOf('/node_modules/');
    if (at === -1) return [];
    const [first, second] = path.slice(at + '/node_modules/'.length).split('/');
    return [first.startsWith('@') ? `${first}/${second}` : first];
  });
  return [...new Set(names)]
    .filter((name) => !name.startsWith('@chordsketch/') && !listed.has(name))
    .sort();
}

export function licenseNotices(repoRoot: string): Plugin {
  return {
    name: 'chordsketch:license-notices',
    generateBundle(_options, bundle) {
      const thirdPartyLicenses = readFileSync(
        resolve(repoRoot, 'THIRD_PARTY_LICENSES.md'),
        'utf8',
      );
      const unlisted = unlistedNpmPackages(
        Object.values(bundle).flatMap((output) =>
          output.type === 'chunk' ? Object.keys(output.modules) : [],
        ),
        listedNpmPackages(thirdPartyLicenses),
      );
      if (unlisted.length > 0) {
        this.error(
          `bundled npm packages missing from THIRD_PARTY_LICENSES.md: ${unlisted.join(', ')}. ` +
            'Add them to the devDependencies of packages/playground, then run ' +
            '`python3 scripts/third-party-licenses.py --install`.',
        );
      }
      this.emitFile({
        type: 'asset',
        fileName: 'THIRD_PARTY_LICENSES.txt',
        source: thirdPartyLicenses,
      });
      this.emitFile({
        type: 'asset',
        fileName: 'NOTICE.txt',
        source: readFileSync(resolve(repoRoot, 'NOTICE'), 'utf8'),
      });
    },
  };
}
