export const DEFAULT_ISLAND_ACCENT = "#34d399";

const MAX_CACHE_ENTRIES = 24;
const colorCache = new Map<string, string>();

export function getCachedAccentColor(artwork: string | null): string | null {
  if (!artwork) {
    return DEFAULT_ISLAND_ACCENT;
  }
  return colorCache.get(artwork) ?? null;
}

export async function extractDominantAccentColor(
  artwork: string | null
): Promise<string> {
  if (!artwork) {
    return DEFAULT_ISLAND_ACCENT;
  }

  const cached = colorCache.get(artwork);
  if (cached) {
    return cached;
  }

  try {
    const img = await loadImage(artwork);
    const size = 24;
    const canvas = document.createElement("canvas");
    canvas.width = size;
    canvas.height = size;

    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) {
      return DEFAULT_ISLAND_ACCENT;
    }

    ctx.drawImage(img, 0, 0, size, size);
    const { data } = ctx.getImageData(0, 0, size, size);

    const accent = computeAccentFromPixels(data);
    if (colorCache.size >= MAX_CACHE_ENTRIES) {
      const oldestKey = colorCache.keys().next().value;
      if (oldestKey !== undefined) {
        colorCache.delete(oldestKey);
      }
    }
    colorCache.set(artwork, accent);
    return accent;
  } catch {
    return DEFAULT_ISLAND_ACCENT;
  }
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("Failed to load artwork"));
    img.src = src;
  });
}

interface Bucket {
  count: number;
  rSum: number;
  gSum: number;
  bSum: number;
  satSum: number;
}

function computeAccentFromPixels(data: Uint8ClampedArray): string {
  const buckets = new Map<number, Bucket>();
  let fallbackR = 0;
  let fallbackG = 0;
  let fallbackB = 0;
  let fallbackCount = 0;

  for (let i = 0; i < data.length; i += 4) {
    const a = data[i + 3];
    if (a < 128) {
      continue;
    }

    const r = data[i];
    const g = data[i + 1];
    const b = data[i + 2];

    const [, sat, light] = rgbToHsl(r, g, b);
    if (light < 0.1 || light > 0.94) {
      continue;
    }

    fallbackR += r;
    fallbackG += g;
    fallbackB += b;
    fallbackCount += 1;

    // 4-bit per channel quantization.
    const key = ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4);
    const existing = buckets.get(key);
    if (existing) {
      existing.count += 1;
      existing.rSum += r;
      existing.gSum += g;
      existing.bSum += b;
      existing.satSum += sat;
    } else {
      buckets.set(key, {
        count: 1,
        rSum: r,
        gSum: g,
        bSum: b,
        satSum: sat,
      });
    }
  }

  let bestBucket: Bucket | null = null;
  let bestScore = -1;

  for (const bucket of buckets.values()) {
    const avgSat = bucket.satSum / bucket.count;
    // Favor saturated, clearly visible album tones over muddy neutrals.
    const score = bucket.count * (0.25 + avgSat * 2.2);
    if (score > bestScore) {
      bestScore = score;
      bestBucket = bucket;
    }
  }

  let avgR: number;
  let avgG: number;
  let avgB: number;

  if (bestBucket) {
    avgR = bestBucket.rSum / bestBucket.count;
    avgG = bestBucket.gSum / bestBucket.count;
    avgB = bestBucket.bSum / bestBucket.count;
  } else if (fallbackCount > 0) {
    avgR = fallbackR / fallbackCount;
    avgG = fallbackG / fallbackCount;
    avgB = fallbackB / fallbackCount;
  } else {
    return DEFAULT_ISLAND_ACCENT;
  }

  const [h, s, l] = rgbToHsl(avgR, avgG, avgB);
  // Ensure good legibility on black (#000000) background.
  const boostedSat = s < 0.08 ? s : Math.max(0.5, Math.min(0.92, s * 1.15));
  const balancedLight = Math.max(0.58, Math.min(0.74, l < 0.5 ? 0.64 : l));

  return `hsl(${Math.round(h * 360)}, ${Math.round(boostedSat * 100)}%, ${Math.round(balancedLight * 100)}%)`;
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;

  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;

  if (max === min) {
    return [0, 0, l];
  }

  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);

  let h = 0;
  if (max === rn) {
    h = (gn - bn) / d + (gn < bn ? 6 : 0);
  } else if (max === gn) {
    h = (bn - rn) / d + 2;
  } else {
    h = (rn - gn) / d + 4;
  }
  h /= 6;

  return [h, s, l];
}
