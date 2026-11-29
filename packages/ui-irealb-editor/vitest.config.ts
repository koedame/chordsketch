import { availableParallelism } from 'node:os';
import { defineConfig } from 'vitest/config';

// happy-dom because the editor builds real DOM elements (form inputs,
// section grids) and dispatches `input`/`change` events.
export default defineConfig({
  test: {
    // Vitest's default is `cores - 1` workers, which is a single serial
    // worker on a 2-core CI runner. Keep at least two so test files
    // overlap their environment start-up.
    maxWorkers: Math.max(2, availableParallelism() - 1),
    environment: 'happy-dom',
    globals: false,
    include: ['tests/**/*.test.ts'],
  },
});
