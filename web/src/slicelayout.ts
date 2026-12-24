export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Pixel height over pixel width, from DICOM PixelSpacing: [distance between
 * rows, distance between columns]. Square when the file does not say.
 */
export function pixelAspectOf(pixelSpacing: [number, number] | null): number {
  return pixelSpacing ? pixelSpacing[0] / pixelSpacing[1] : 1;
}

/**
 * Largest centred rectangle in the canvas with the image's physical
 * proportions, so that a round structure is drawn round even when the scanner
 * used pixels that are not square.
 */
export function fitImage(
  canvasWidth: number,
  canvasHeight: number,
  cols: number,
  rows: number,
  pixelAspect: number
): Rect {
  const imageAspect = cols / (rows * pixelAspect);
  const width = Math.min(canvasWidth, Math.round(canvasHeight * imageAspect));
  const height = Math.min(canvasHeight, Math.round(canvasWidth / imageAspect));
  return {
    x: Math.round((canvasWidth - width) / 2),
    y: Math.round((canvasHeight - height) / 2),
    width,
    height,
  };
}
