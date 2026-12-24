import { describe, expect, it, vi } from "vitest";
import type { SliceData } from "./api";
import { SliceCache } from "./slicecache";

const slice = (value: number): SliceData => ({
  rows: 1,
  cols: 1,
  huCalibrated: true,
  inverted: false,
  pixels: new Int16Array([value]),
});

describe("SliceCache", () => {
  it("fetches each slice once, even when asked twice before it arrives", async () => {
    const fetchOne = vi.fn(async (n: number) => slice(n));
    const cache = new SliceCache(fetchOne);
    await Promise.all([cache.load(3), cache.load(3)]);
    expect((await cache.load(3)).pixels[0]).toBe(3);
    expect(fetchOne).toHaveBeenCalledTimes(1);
  });

  it("retries a slice whose fetch failed", async () => {
    const fetchOne = vi
      .fn<(n: number) => Promise<SliceData>>()
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValue(slice(7));
    const cache = new SliceCache(fetchOne);
    await expect(cache.load(0)).rejects.toThrow("offline");
    expect(cache.has(0)).toBe(false);
    expect((await cache.load(0)).pixels[0]).toBe(7);
  });

  it("drops the least recently viewed slice beyond its limit", async () => {
    const cache = new SliceCache(async (n) => slice(n), 2);
    await cache.load(0);
    await cache.load(1);
    await cache.load(0);
    await cache.load(2);
    expect([0, 1, 2].map((n) => cache.has(n))).toEqual([true, false, true]);
  });
});
