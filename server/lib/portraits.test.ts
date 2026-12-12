import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { mkdtempSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { deflateSync } from 'node:zlib';
import { encodeChunks, encodeTextChunk, type PngChunk } from './png.ts';
import { isAnimated, makeThumbnail, portraitResponse } from './portraits.ts';

/** A real RGBA PNG, `width` × `height`, carrying a card-sized text chunk like a card does. */
function png(width: number, height: number, extra: PngChunk[] = []): Uint8Array {
  const header = new Uint8Array(13);
  const view = new DataView(header.buffer);
  view.setUint32(0, width);
  view.setUint32(4, height);
  header.set([8, 6, 0, 0, 0], 8); // 8-bit RGBA, no interlace
  const rows = new Uint8Array(height * (1 + width * 4));
  for (let y = 0; y < height; y++) {
    const row = y * (1 + width * 4);
    for (let x = 0; x < width; x++) rows.set([x % 256, y % 256, 128, 255], row + 1 + x * 4);
  }
  return encodeChunks([
    { name: 'IHDR', data: header },
    ...extra,
    encodeTextChunk('chara', 'x'.repeat(200_000)),
    { name: 'IDAT', data: deflateSync(rows) },
    { name: 'IEND', data: new Uint8Array(0) },
  ]);
}

const acTL: PngChunk = { name: 'acTL', data: new Uint8Array(8) };

async function dimensions(bytes: Uint8Array) {
  const { width, height, format } = await new Bun.Image(bytes).metadata();
  return { width, height, format };
}

describe('isAnimated', () => {
  test('a still PNG is not; an APNG is', () => {
    expect(isAnimated(png(4, 4))).toBe(false);
    expect(isAnimated(png(4, 4, [acTL]))).toBe(true);
  });

  test('only an acTL before the image data makes an APNG', () => {
    const late = encodeChunks([
      { name: 'IHDR', data: new Uint8Array(13) },
      { name: 'IDAT', data: new Uint8Array(1) },
      acTL,
      { name: 'IEND', data: new Uint8Array(0) },
    ]);
    expect(isAnimated(late)).toBe(false);
  });

  test('a GIF is left alone; a WebP only when it says it is animated', () => {
    expect(isAnimated(new TextEncoder().encode('GIF89a......'))).toBe(true);
    const webp = (chunk: string, flags: number) => {
      const bytes = new Uint8Array(30);
      bytes.set(new TextEncoder().encode(`RIFF\0\0\0\0WEBP${chunk}`));
      bytes[20] = flags;
      return bytes;
    };
    expect(isAnimated(webp('VP8X', 0x02))).toBe(true);
    expect(isAnimated(webp('VP8X', 0x10))).toBe(false);
    expect(isAnimated(webp('VP8 ', 0x02))).toBe(false);
    expect(isAnimated(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]))).toBe(false);
  });
});

describe('makeThumbnail', () => {
  test('brings the shorter side down to the size, as WebP without the card text', async () => {
    const source = png(300, 450);
    const face = await makeThumbnail(source, 'face');
    expect(face).not.toBeNull();
    expect(await dimensions(face!)).toEqual({ width: 256, height: 384, format: 'webp' });
    expect(face!.byteLength).toBeLessThan(source.byteLength / 10);
  });

  test('never enlarges, but still drops the card text', async () => {
    const card = await makeThumbnail(png(300, 450), 'card');
    expect(await dimensions(card!)).toEqual({ width: 300, height: 450, format: 'webp' });
    expect(card!.byteLength).toBeLessThan(100_000);
  });

  test('serves the original for an animation or anything it cannot read', async () => {
    expect(await makeThumbnail(png(300, 450, [acTL]), 'face')).toBeNull();
    expect(await makeThumbnail(new Uint8Array([1, 2, 3, 4]), 'face')).toBeNull();
  });
});

describe('portraitResponse', () => {
  let dir = '';
  let path = '';
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'wc-portraits-'));
    path = join(dir, 'Alice.png');
    writeFileSync(path, png(300, 450));
  });
  afterAll(() => rmSync(dir, { recursive: true, force: true }));

  const get = (query = '', headers: Record<string, string> = {}) =>
    portraitResponse(
      new Request(`http://localhost/api/characters/Alice.png/image${query}`, { headers }),
      path,
      'image/png',
    );

  test('no size is the original file, byte for byte', async () => {
    const response = (await get('?v=3'))!;
    expect(response.headers.get('content-type')).toBe('image/png');
    expect(response.headers.get('cache-control')).toBe('no-cache');
    expect(new Uint8Array(await response.arrayBuffer())).toEqual(await Bun.file(path).bytes());
  });

  test('a named size is the thumbnail; an unknown one is the original', async () => {
    const face = (await get('?v=3&size=face'))!;
    expect(face.headers.get('content-type')).toBe('image/webp');
    expect(await dimensions(new Uint8Array(await face.arrayBuffer()))).toMatchObject({
      width: 256,
      height: 384,
    });
    const unknown = (await get('?size=huge'))!;
    expect(unknown.headers.get('content-type')).toBe('image/png');
  });

  test('each size has its own validator, and a matching one is a 304', async () => {
    const full = (await get())!.headers.get('etag')!;
    const face = (await get('?size=face'))!.headers.get('etag')!;
    expect(full).not.toBe(face);
    const again = (await get('?size=face', { 'if-none-match': face }))!;
    expect(again.status).toBe(304);
    expect(await again.text()).toBe('');
    expect((await get('', { 'if-none-match': face }))!.status).toBe(200);
  });

  test('an edited file is a new validator and a new thumbnail', async () => {
    const before = (await get('?size=face'))!.headers.get('etag')!;
    writeFileSync(path, png(200, 200));
    utimesSync(path, new Date(), new Date(Date.now() + 5000));
    const after = (await get('?size=face', { 'if-none-match': before }))!;
    expect(after.status).toBe(200);
    expect(await dimensions(new Uint8Array(await after.arrayBuffer()))).toMatchObject({
      width: 200,
      height: 200,
    });
  });

  test('a missing file is null, for the route to answer', async () => {
    const response = await portraitResponse(
      new Request('http://localhost/x?size=face'),
      join(dir, 'gone.png'),
      'image/png',
    );
    expect(response).toBeNull();
  });
});
