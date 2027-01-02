import { readFileSync } from 'node:fs';
import { beforeEach, describe, expect, test, vi } from 'vitest';

const openUrl = vi.fn(async (_url: string) => {});
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl }));
const message = vi.fn(async (_text: string) => {});
vi.mock('@tauri-apps/plugin-dialog', () => ({ message }));

const { ErrorBoundary } = await import('../src/ErrorBoundary');

const REPORT_URL = 'https://github.com/koedame/chordsketch/issues/new';

describe('the Report button on the error screen', () => {
  beforeEach(() => {
    openUrl.mockClear();
    message.mockClear();
    vi.stubGlobal('window', { open: vi.fn() });
  });

  test('opens the new-issue page in the system browser', () => {
    new ErrorBoundary({ children: null }).handleReport();
    expect(openUrl).toHaveBeenCalledExactlyOnceWith(REPORT_URL);
  });

  test('shows the address in a dialog when the browser cannot be opened', async () => {
    openUrl.mockRejectedValueOnce(new Error('no browser'));
    new ErrorBoundary({ children: null }).handleReport();
    await vi.waitFor(() => expect(message).toHaveBeenCalledOnce());
    expect(message.mock.calls[0][0]).toContain(REPORT_URL);
  });

  test('is allowed to open exactly the homepage and the new-issue page', () => {
    const capability = JSON.parse(
      readFileSync(new URL('../src-tauri/capabilities/default.json', import.meta.url), 'utf8'),
    ) as { permissions: (string | { identifier: string; allow: { url: string }[] })[] };
    const opener = capability.permissions.filter((p) =>
      (typeof p === 'string' ? p : p.identifier).startsWith('opener:'),
    );
    expect(opener).toEqual([
      {
        identifier: 'opener:allow-open-url',
        allow: [{ url: 'https://github.com/koedame/chordsketch' }, { url: REPORT_URL }],
      },
    ]);
  });
});
