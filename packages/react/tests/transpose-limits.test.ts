// @vitest-environment node
import { describe, expect, test } from 'vitest';

import * as root from '../src/index';

describe('transpose limits', () => {
  test('exports the same four constants as the Vue and Svelte packages', () => {
    expect(root.TRANSPOSE_MIN).toBe(-11);
    expect(root.TRANSPOSE_MAX).toBe(11);
    expect(root.TRANSPOSE_DEFAULT_MIN).toBe(-6);
    expect(root.TRANSPOSE_DEFAULT_MAX).toBe(6);
  });
});
