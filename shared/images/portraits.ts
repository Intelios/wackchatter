/**
 * Portraits at the size they are drawn.
 *
 * A card's PNG is the full painting plus the card itself in text chunks, often well over a
 * megabyte, and a browser decodes every pixel of it however small it is shown. So the three
 * routes that serve a portrait (a character's, a persona's, a Co-Creator session's) take
 * `?size=`: a named size answers with a WebP whose shorter side is that many device pixels,
 * never enlarged; no size is the original file, byte for byte.
 *
 * Two sizes, chosen from what the interface draws, at twice the CSS size for HiDPI screens:
 * `face` for every round or small face (80px at most), `card` for card grids whose tiles
 * stay under 320px wide. Anything shown larger, or read as data, keeps the original.
 */

export const PORTRAIT_SIZES = { face: 256, card: 640 } as const;

export type PortraitSize = keyof typeof PORTRAIT_SIZES;

export function isPortraitSize(value: unknown): value is PortraitSize {
  return typeof value === 'string' && Object.hasOwn(PORTRAIT_SIZES, value);
}

/** The routes that understand `?size=`; any other URL (a blob, a data URL) is left alone. */
const SIZED_ROUTE =
  /^\/api\/(?:characters\/[^/?#]+\/image|personas\/[^/?#]+\/avatar|cocreator\/[^/?#]+\/avatar)(?:\?[^#]*)?$/;

/** `url` asking for the portrait at `size`, keeping its cache-busting version. */
export function portraitAt(url: string, size: PortraitSize): string {
  if (!SIZED_ROUTE.test(url)) return url;
  return `${url}${url.includes('?') ? '&' : '?'}size=${size}`;
}

/**
 * The dimensions that bring the shorter side down to `target`, keeping the aspect ratio.
 * An image already that small keeps its own: a thumbnail is never enlarged.
 */
export function thumbnailDimensions(
  width: number,
  height: number,
  target: number,
): { width: number; height: number } {
  const scale = Math.min(1, target / Math.min(width, height));
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}
