package kz.snake2048.assistant;

import java.util.Arrays;

/** A fresh board must remain pixel-identical for a short quiet interval. */
final class FrameStability {
  static final long QUIET_NANOS = 32_000_000L;
  private final long minimumFrameNanos;
  private int[] pixels;
  private long changedAt;

  FrameStability(long minimumFrameNanos) {
    this.minimumFrameNanos = minimumFrameNanos;
  }

  // Takes ownership of the newly allocated pixels; callers must not mutate them.
  void observe(int[] next, long frameNanos, long nowNanos) {
    if (frameNanos < minimumFrameNanos || next == null || next.length == 0) return;
    if (!Arrays.equals(pixels, next)) {
      pixels = next;
      changedAt = Math.min(frameNanos, nowNanos);
    }
  }

  boolean stable(long nowNanos) {
    return pixels != null && nowNanos - changedAt >= QUIET_NANOS;
  }

  int[] stablePixels(long nowNanos) {
    return stable(nowNanos) ? pixels : null;
  }

  long remainingNanos(long nowNanos) {
    return pixels == null ? QUIET_NANOS : Math.max(0, QUIET_NANOS - (nowNanos - changedAt));
  }
}
