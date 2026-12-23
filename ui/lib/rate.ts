/** How much of the past the speed needs before it means anything. */
const MIN_SPAN_MS = 2000;

/**
 * Speed and time left, from "bytes done so far" samples over the last
 * `windowMs`. A gap longer than the window drops everything before it; a
 * shorter pause needs [`RateMeter.reset`], or it counts as transfer time.
 */
export class RateMeter {
  private samples: { bytes: number; atMs: number }[] = [];

  constructor(private readonly windowMs = 5000) {}

  reset() {
    this.samples = [];
  }

  add(bytesDone: number, atMs: number) {
    const last = this.samples[this.samples.length - 1];
    if (last) {
      // Fewer bytes than before is another run.
      if (bytesDone < last.bytes) this.reset();
      else if (atMs < last.atMs) return;
      else if (atMs === last.atMs) this.samples.pop();
    }
    this.samples.push({ bytes: bytesDone, atMs });
    while (this.samples[0].atMs < atMs - this.windowMs) this.samples.shift();
  }

  /** Bytes per second; 0 until 2 s of samples. */
  rate(): number {
    const first = this.samples[0];
    const last = this.samples[this.samples.length - 1];
    if (!first || last.atMs - first.atMs < MIN_SPAN_MS) return 0;
    return ((last.bytes - first.bytes) * 1000) / (last.atMs - first.atMs);
  }

  /** Infinity when the rate is 0. */
  secondsLeft(remaining: number): number {
    const rate = this.rate();
    return rate > 0 ? remaining / rate : Infinity;
  }
}
