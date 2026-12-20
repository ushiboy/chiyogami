import { describe, expect, it } from 'vitest';

import { renderCel } from './core';

const PALETTE = new Uint8Array([0, 0, 0, 0, 0x33, 0x44, 0x55, 0xff]);

describe('renderCel', () => {
  it('turns palette indices into RGBA through the wasm core', () => {
    expect(renderCel(new Uint8Array([1, 0]), PALETTE)).toEqual(
      new Uint8ClampedArray([0x33, 0x44, 0x55, 0xff, 0, 0, 0, 0]),
    );
  });

  it('refuses an index outside the palette', () => {
    expect(() => renderCel(new Uint8Array([2]), PALETTE)).toThrow(/outside the palette/);
  });
});
