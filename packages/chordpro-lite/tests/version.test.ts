import { describe, expect, it } from 'vitest';
import packageJson from '../package.json' with { type: 'json' };
import { version } from '../src/index';

describe('version', () => {
  it('is a function returning the manifest version, as in the framework packages', () => {
    expect(version()).toBe(packageJson.version);
  });
});
