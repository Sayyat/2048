package kz.snake2048.assistant;

/** Monotonic-clock policy: a tap never implies that the overlay disappeared. */
final class WinWait {
  enum Action {
    WAIT,
    TAP,
    TIMEOUT
  }

  private long started = -1, lastTap = -1, cleanSince = -1;
  private int seen, cleanReads;

  boolean active() {
    return started >= 0;
  }

  boolean timedOut(long now) {
    return active() && now - started >= 60_000;
  }

  void reset() {
    started = lastTap = cleanSince = -1;
    seen = cleanReads = 0;
  }

  Action observeWin(long now) {
    if (!active()) started = now;
    cleanSince = -1;
    cleanReads = 0;
    seen++;
    if (timedOut(now)) return Action.TIMEOUT;
    if (seen >= 2 && (lastTap < 0 || now - lastTap >= 3_000)) {
      lastTap = now;
      return Action.TAP;
    }
    return Action.WAIT;
  }

  boolean allowBoard(long now, boolean stable) {
    if (!active()) return true;
    if (!stable) {
      cleanSince = -1;
      cleanReads = 0;
      return false;
    }
    if (cleanSince < 0) cleanSince = now;
    cleanReads++;
    if (cleanReads >= 3 && now - cleanSince >= 1_500 && (lastTap < 0 || now - lastTap >= 2_000)) {
      reset();
      return true;
    }
    return false;
  }
}
