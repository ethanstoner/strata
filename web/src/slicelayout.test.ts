import { describe, expect, it } from "vitest";
import { fitImage, pixelAspectOf } from "./slicelayout";

describe("fitImage", () => {
  it("letterboxes a square image", () => {
    expect(fitImage(800, 600, 512, 512, 1)).toEqual({ x: 100, y: 0, width: 600, height: 600 });
    expect(fitImage(600, 800, 512, 512, 1)).toEqual({ x: 0, y: 100, width: 600, height: 600 });
  });

  it("uses the pixel spacing, not just the pixel counts", () => {
    // 64 columns 1 mm apart by 32 rows 2 mm apart: a 64 mm square.
    const aspect = pixelAspectOf([2, 1]);
    expect(fitImage(800, 600, 64, 32, aspect)).toEqual({ x: 100, y: 0, width: 600, height: 600 });
  });

  it("assumes square pixels when the spacing is unknown", () => {
    expect(pixelAspectOf(null)).toBe(1);
  });
});
