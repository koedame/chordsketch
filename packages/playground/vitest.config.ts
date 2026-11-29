import { availableParallelism } from 'node:os';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    // Vitest's default is `cores - 1` workers, which is a single serial
    // worker on a 2-core CI runner. Keep at least two so test files
    // overlap their environment start-up.
    maxWorkers: Math.max(2, availableParallelism() - 1),
    environment: 'node',
    // The docs SSG URI sanitiser carries the adversarial-input
    // coverage a sanitiser needs — Playwright cannot reach the hook
    // because the canonical Markdown sources contain no malicious
    // URIs.
    include: ['tests/**/*.test.ts', 'tests/**/*.test.tsx'],
  },
});
