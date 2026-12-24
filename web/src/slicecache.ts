import type { SliceData } from "./api";

/**
 * Fetches and remembers the slices of one series.
 *
 * Each series gets its own instance. Slices are keyed by ordinal alone, so a
 * cache shared between series would let a late response for the previous
 * patient fill in a slice of the next one.
 */
export class SliceCache {
  private slices = new Map<number, SliceData>();
  private inFlight = new Map<number, Promise<SliceData>>();

  /** `limit` bounds memory: a 512x512 slice is 0.5 MB and a study can have thousands. */
  constructor(
    private fetchOne: (ordinal: number) => Promise<SliceData>,
    private limit = 256
  ) {}

  has(ordinal: number): boolean {
    return this.slices.has(ordinal) || this.inFlight.has(ordinal);
  }

  load(ordinal: number): Promise<SliceData> {
    const cached = this.slices.get(ordinal);
    if (cached) {
      // Re-insert so the least recently viewed slice is the first key.
      this.slices.delete(ordinal);
      this.slices.set(ordinal, cached);
      return Promise.resolve(cached);
    }
    const pending = this.inFlight.get(ordinal);
    if (pending) return pending;

    const request = this.fetchOne(ordinal)
      .then((data) => {
        this.slices.set(ordinal, data);
        if (this.slices.size > this.limit) {
          this.slices.delete(this.slices.keys().next().value!);
        }
        return data;
      })
      // Also on failure, so that the slice can be asked for again.
      .finally(() => this.inFlight.delete(ordinal));
    this.inFlight.set(ordinal, request);
    return request;
  }
}
