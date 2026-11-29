import { svelte } from '@sveltejs/vite-plugin-svelte';
import { availableParallelism } from 'node:os';
import { defineConfig } from 'vitest/config';

// Vitest runs the components through the real Svelte compiler, so
// the tests exercise the same output a consumer's bundler produces.
// `resolve.conditions` adds the `browser` condition so
// `@testing-library/svelte` mounts against the client-side runtime
// rather than the SSR one.
export default defineConfig({
  plugins: [svelte()],
  resolve: {
    conditions: ['browser'],
  },
  test: {
    // Vitest's default is `cores - 1` workers, which is a single serial
    // worker on a 2-core CI runner. Keep at least two so test files
    // overlap their environment start-up.
    maxWorkers: Math.max(2, availableParallelism() - 1),
    environment: 'happy-dom',
    globals: false,
  },
});
