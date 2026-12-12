import { describe, expect, test } from 'bun:test';
import { isPortraitSize, portraitAt, thumbnailDimensions } from './portraits.ts';

describe('portraitAt', () => {
  test('asks each portrait route for the size, keeping its version', () => {
    expect(portraitAt('/api/characters/Alice.png/image', 'face')).toBe(
      '/api/characters/Alice.png/image?size=face',
    );
    expect(portraitAt('/api/characters/Alice%20B.png/image?v=17', 'card')).toBe(
      '/api/characters/Alice%20B.png/image?v=17&size=card',
    );
    expect(portraitAt('/api/personas/p-1/avatar?v=me.png', 'face')).toBe(
      '/api/personas/p-1/avatar?v=me.png&size=face',
    );
    expect(portraitAt('/api/cocreator/s-1/avatar?v=3', 'face')).toBe(
      '/api/cocreator/s-1/avatar?v=3&size=face',
    );
  });

  test('leaves anything else alone', () => {
    for (const url of [
      'blob:http://localhost:5173/0b6f',
      'data:image/png;base64,iVBORw0KGgo=',
      '/api/characters/Alice.png/export?format=png',
      '/api/backgrounds/sky.png',
      'https://example.com/api/characters/Alice.png/image',
    ]) {
      expect(portraitAt(url, 'face')).toBe(url);
    }
  });
});

describe('thumbnailDimensions', () => {
  test('brings the shorter side down to the target, keeping the shape', () => {
    expect(thumbnailDimensions(1024, 1536, 256)).toEqual({ width: 256, height: 384 });
    expect(thumbnailDimensions(1536, 1024, 256)).toEqual({ width: 384, height: 256 });
    expect(thumbnailDimensions(768, 1376, 640)).toEqual({ width: 640, height: 1147 });
  });

  test('never enlarges', () => {
    expect(thumbnailDimensions(600, 900, 640)).toEqual({ width: 600, height: 900 });
    expect(thumbnailDimensions(256, 256, 256)).toEqual({ width: 256, height: 256 });
  });

  test('a sliver keeps at least a pixel', () => {
    expect(thumbnailDimensions(10_000, 2, 1)).toEqual({ width: 5000, height: 1 });
    expect(thumbnailDimensions(4000, 3, 1)).toEqual({ width: 1333, height: 1 });
  });
});

test('isPortraitSize accepts only the named sizes', () => {
  expect(isPortraitSize('face')).toBe(true);
  expect(isPortraitSize('card')).toBe(true);
  for (const value of ['', 'full', '256', 'toString', '__proto__', null, undefined, 256]) {
    expect(isPortraitSize(value)).toBe(false);
  }
});
