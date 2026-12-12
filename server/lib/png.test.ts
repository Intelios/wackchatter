import { describe, expect, test } from 'bun:test';
import {
  decodeTextChunk,
  encodeChunks,
  encodeTextChunk,
  extractChunks,
  PNG_SIGNATURE,
  readTextChunks,
  replaceTextChunks,
} from './png.ts';

/** Every byte value but the separator, so nothing can hide behind an ASCII-only fixture. */
const EVERY_BYTE = Uint8Array.from({ length: 255 }, (_, index) => index + 1);
const EVERY_CHAR = String.fromCharCode(...EVERY_BYTE);

function minimalPng(): Uint8Array {
  return encodeChunks([
    { name: 'IHDR', data: new Uint8Array(13) },
    { name: 'IDAT', data: new Uint8Array([1, 2, 3]) },
    { name: 'IEND', data: new Uint8Array(0) },
  ]);
}

describe('tEXt chunks', () => {
  // The PNG spec says ISO 8859-1: each byte is the code point of the same value.
  test('decode maps every byte to the code point of the same value', () => {
    const data = new Uint8Array([...Buffer.from('chara', 'latin1'), 0, ...EVERY_BYTE]);
    const { keyword, text } = decodeTextChunk(data);
    expect(keyword).toBe('chara');
    expect(text).toBe(EVERY_CHAR);
  });

  test('decode reads a chunk that is a view into a larger buffer', () => {
    const backing = new Uint8Array([9, 9, 9, ...Buffer.from('ccv3'), 0, 65, 66, 9, 9]);
    const { keyword, text } = decodeTextChunk(backing.subarray(3, 10));
    expect(keyword).toBe('ccv3');
    expect(text).toBe('AB');
  });

  test('encode keeps the low byte of each code unit', () => {
    const chunk = encodeTextChunk('chara', `${EVERY_CHAR}Ł`);
    expect(chunk.name).toBe('tEXt');
    expect([...chunk.data]).toEqual([...Buffer.from('chara'), 0, ...EVERY_BYTE, 0x41]);
  });

  test('a text chunk survives a write and a read unchanged', () => {
    const base64 = Buffer.from(JSON.stringify({ name: 'Zoë 🌙' })).toString('base64');
    const png = replaceTextChunks(minimalPng(), ['chara'], [{ keyword: 'chara', text: base64 }]);

    expect(readTextChunks(png)).toEqual([{ keyword: 'chara', text: base64 }]);
    expect([...png.subarray(0, 8)]).toEqual([...PNG_SIGNATURE]);
    // Spliced in before IEND, image data untouched.
    expect(extractChunks(png).map((chunk) => chunk.name)).toEqual(['IHDR', 'IDAT', 'tEXt', 'IEND']);
  });
});
