import { describe, expect, it } from 'vitest';

import { celToPng, renderCel } from './core';

const PALETTE = new Uint8Array([0, 0, 0, 0, 0x33, 0x44, 0x55, 0xff]);
const PALETTE_WITH_A_STRAY_BYTE = new Uint8Array([0, 0, 0, 0, 0x33]);
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

function sizeInHeader(png: Uint8Array): [number, number] {
  const header = new DataView(png.buffer, png.byteOffset, png.byteLength);
  return [header.getUint32(16), header.getUint32(20)];
}

describe('renderCel', () => {
  it('turns palette indices into RGBA through the wasm core', () => {
    expect(renderCel(new Uint8Array([1, 0]), PALETTE)).toEqual(
      new Uint8ClampedArray([0x33, 0x44, 0x55, 0xff, 0, 0, 0, 0]),
    );
  });

  it('refuses an index outside the palette', () => {
    expect(() => renderCel(new Uint8Array([2]), PALETTE)).toThrow(/outside the palette/);
  });

  it('refuses a palette that is not whole RGBA entries', () => {
    expect(() => renderCel(new Uint8Array([0]), PALETTE_WITH_A_STRAY_BYTE)).toThrow(/four RGBA bytes/);
  });
});

describe('celToPng', () => {
  it('keeps an opaque palette entry zero in the native one-pixel PNG', () => {
    const png = celToPng(1, new Uint8Array([0]), new Uint8Array([1, 2, 3, 255]));
    expect(png.toHex()).toBe(
      '89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c63616462fe0f000128010a1dbc9da40000000049454e44ae426082',
    );
  });

  it('refuses zero width and oversized previews', () => {
    expect(() => celToPng(0, new Uint8Array([0]), PALETTE)).toThrow(/fill rows/);
    expect(() => celToPng(1025, new Uint8Array(1025), PALETTE)).toThrow(/resource limit/);
    expect(() => renderCel(new Uint8Array(1024 * 1024 + 1), PALETTE)).toThrow(/resource limit/);
  });

  it('encodes a cel as a PNG of its width and rows through the wasm core', () => {
    const png = celToPng(3, new Uint8Array([1, 0, 1, 0, 1, 0]), PALETTE);

    expect(Array.from(png.subarray(0, 8))).toEqual(PNG_SIGNATURE);
    expect(sizeInHeader(png)).toEqual([3, 2]);
  });

  it('refuses pixels that do not fill rows of the width', () => {
    expect(() => celToPng(2, new Uint8Array([0, 1, 0]), PALETTE)).toThrow(/fill rows/);
  });

  it('refuses a palette that is not whole RGBA entries', () => {
    expect(() => celToPng(1, new Uint8Array([0]), PALETTE_WITH_A_STRAY_BYTE)).toThrow(/four RGBA bytes/);
  });
});
