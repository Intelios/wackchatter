/**
 * Serving a portrait, whole or at the size it is drawn (`shared/images/portraits.ts`).
 *
 * A sized request is resized once and kept in a small in-memory cache keyed by the file's
 * absolute path, size and modification time, so an edited or replaced portrait is a new
 * key and a library move cannot serve one library's picture for another. That is also why
 * the cache owes nothing to `quiesce()`: it holds nothing that a moved `PATHS` makes wrong.
 *
 * Every answer carries a validator, so the browser's revalidation (`no-cache`, because the
 * URLs are stable per file) is a 304 rather than the file again.
 */

import { type Stats, statSync } from 'node:fs';
import {
  isPortraitSize,
  PORTRAIT_SIZES,
  type PortraitSize,
  thumbnailDimensions,
} from '../../shared/images/portraits.ts';
import { PNG_SIGNATURE } from './png.ts';

const THUMBNAIL_TYPE = 'image/webp';
const THUMBNAIL_QUALITY = 85;
/** Bigger than any portrait anyone paints; a larger one is served as it is. */
const MAX_PIXELS = 40_000_000;
/** What the cache may hold. A face is ~20 KB and a card tile ~80 KB, so this is hundreds. */
const CACHE_BYTES = 24 * 1024 * 1024;
const CACHE_ENTRIES = 2000;
/** Resizes in flight at once, so opening a grid of a hundred cards cannot read them all. */
const RESIZING_AT_ONCE = 4;

/** Encoded thumbnail bytes, owning their buffer so they can be a response body. */
type Thumbnail = Uint8Array<ArrayBuffer>;

/**
 * Whether resizing would freeze an animation: an APNG (`acTL` before the first `IDAT`), an
 * animated WebP (the VP8X animation flag), or a GIF, which is left alone whatever it holds.
 */
export function isAnimated(bytes: Uint8Array): boolean {
  if (PNG_SIGNATURE.every((byte, index) => bytes[index] === byte)) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    let offset = PNG_SIGNATURE.length;
    while (offset + 8 <= bytes.length) {
      const length = view.getUint32(offset);
      const name = String.fromCharCode(...bytes.subarray(offset + 4, offset + 8));
      if (name === 'acTL') return true;
      if (name === 'IDAT' || name === 'IEND') return false;
      offset += 12 + length;
    }
    return false;
  }
  if (ascii(bytes, 0, 4) === 'GIF8') return true;
  if (ascii(bytes, 0, 4) === 'RIFF' && ascii(bytes, 8, 12) === 'WEBP') {
    return ascii(bytes, 12, 16) === 'VP8X' && ((bytes[20] ?? 0) & 0x02) !== 0;
  }
  return false;
}

function ascii(bytes: Uint8Array, start: number, end: number): string {
  return String.fromCharCode(...bytes.subarray(start, end));
}

/**
 * The portrait at `size` as WebP, or null when the original should be served instead: an
 * animation, a format the codec cannot read, or an image too large to decode safely.
 */
export async function makeThumbnail(
  bytes: Uint8Array,
  size: PortraitSize,
): Promise<Thumbnail | null> {
  if (isAnimated(bytes)) return null;
  try {
    const image = new Bun.Image(bytes, { maxPixels: MAX_PIXELS });
    const { width, height } = await image.metadata();
    const target = thumbnailDimensions(width, height, PORTRAIT_SIZES[size]);
    const encoded = await image
      .resize(target.width, target.height)
      .webp({ quality: THUMBNAIL_QUALITY })
      .bytes();
    return new Uint8Array(encoded);
  } catch {
    return null;
  }
}

// --- The cache ------------------------------------------------------------------------------

/** A made thumbnail, or null for "serve the original" (remembered so it is not retried). */
const made = new Map<string, Thumbnail | null>();
let madeBytes = 0;
const making = new Map<string, Promise<Thumbnail | null>>();

function remember(key: string, thumbnail: Thumbnail | null): void {
  made.set(key, thumbnail);
  madeBytes += thumbnail?.byteLength ?? 0;
  while (madeBytes > CACHE_BYTES || made.size > CACHE_ENTRIES) {
    const oldest = made.keys().next().value;
    if (oldest === undefined) break;
    madeBytes -= made.get(oldest)?.byteLength ?? 0;
    made.delete(oldest);
  }
}

let running = 0;
const queue: (() => void)[] = [];

/** Run `work` once a resize slot is free; a finished one hands its slot straight on. */
async function inTurn<T>(work: () => Promise<T>): Promise<T> {
  if (running < RESIZING_AT_ONCE) running++;
  else await new Promise<void>((resolve) => queue.push(resolve));
  try {
    return await work();
  } finally {
    const next = queue.shift();
    if (next) next();
    else running--;
  }
}

function versionOf(stat: Stats): string {
  return `${stat.size.toString(36)}-${Math.round(stat.mtimeMs * 1000).toString(36)}`;
}

function thumbnailOf(path: string, stat: Stats, size: PortraitSize): Promise<Thumbnail | null> {
  const key = `${path}\0${size}\0${versionOf(stat)}`;
  if (made.has(key)) {
    const known = made.get(key) ?? null;
    made.delete(key);
    made.set(key, known);
    return Promise.resolve(known);
  }
  const pending = making.get(key);
  if (pending) return pending;
  const work = inTurn(async () => makeThumbnail(await Bun.file(path).bytes(), size))
    .catch(() => null)
    .then((thumbnail) => {
      making.delete(key);
      remember(key, thumbnail);
      return thumbnail;
    });
  making.set(key, work);
  return work;
}

/** Whether an `If-None-Match` header names `etag` (weak comparison, as for GET). */
function matches(header: string | null, etag: string): boolean {
  if (!header) return false;
  if (header.trim() === '*') return true;
  const bare = etag.replace(/^W\//, '');
  return header.split(',').some((tag) => tag.trim().replace(/^W\//, '') === bare);
}

/**
 * Answer a portrait request for the file at `path`: the original as `contentType`, or the
 * size its `?size=` names. Null when there is no such file, for the route's own 404.
 */
export async function portraitResponse(
  request: Request,
  path: string,
  contentType: string,
): Promise<Response | null> {
  const stat = statSync(path, { throwIfNoEntry: false });
  if (!stat?.isFile()) return null;

  const asked = new URL(request.url).searchParams.get('size');
  const size = isPortraitSize(asked) ? asked : null;
  const etag = `W/"${size ?? 'full'}-${versionOf(stat)}"`;
  // The filename is stable while its contents change on edit, so always revalidate.
  const headers = { 'cache-control': 'no-cache', etag };
  if (matches(request.headers.get('if-none-match'), etag)) {
    return new Response(null, { status: 304, headers });
  }

  const thumbnail = size ? await thumbnailOf(path, stat, size) : null;
  if (thumbnail) {
    return new Response(thumbnail, { headers: { ...headers, 'content-type': THUMBNAIL_TYPE } });
  }
  return new Response(Bun.file(path), { headers: { ...headers, 'content-type': contentType } });
}
