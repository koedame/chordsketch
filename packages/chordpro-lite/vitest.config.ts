import { availableParallelism } from 'node:os';
import { defineConfig } from 'vitest/config';

// The package touches no DOM API, so the tests run in plain Node —
// unlike the React packages there is no jsdom environment to set up.
export default defineConfig({
  test: {
    // Vitest's default is `cores - 1` workers, which is a single serial
    // worker on a 2-core CI runner. Keep at least two so test files
    // overlap their environment start-up.
    maxWorkers: Math.max(2, availableParallelism() - 1),
    environment: 'node',
    globals: false,
  },
});
