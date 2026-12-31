import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = fileURLToPath(new URL('../../..', import.meta.url));

const NOTICES = {
  Licenses: 'THIRD_PARTY_LICENSES.md',
  Notice: 'NOTICE',
};

const PAGES = {
  './': { ...NOTICES, 'Font licenses': 'packages/playground/public/font-licenses.txt' },
  './chordpro/': NOTICES,
  './irealpro/': NOTICES,
  './vue/': NOTICES,
  './svelte/': NOTICES,
};

for (const [route, links] of Object.entries(PAGES)) {
  test(`${route} links to the license texts the site ships with`, async ({ page, request }) => {
    await page.goto(route);

    for (const [text, source] of Object.entries(links)) {
      const link = page.getByRole('contentinfo').or(page.getByRole('navigation')).locator('a', {
        hasText: new RegExp(`^\\s*${text}\\s*$`),
      });
      await expect(link).toBeVisible();

      const href = await link.getAttribute('href');
      const response = await request.get(new URL(href!, page.url()).href);
      expect(response.status()).toBe(200);
      expect(response.headers()['content-type']).toContain('text/plain');
      expect(await response.text()).toBe(readFileSync(resolve(REPO_ROOT, source), 'utf8'));
    }
  });
}
