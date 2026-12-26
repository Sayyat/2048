package kz.snake2048.assistant;

/** Terminal recovery need not wait for the user's normal playing pace. */
final class ActionTiming {
  private static final long[] DELAYS = {1500, 700, 250, 0};

  static long delayMillis(boolean singleStep, boolean terminal, String action, int speed) {
    return singleStep || (terminal && "UNDO".equals(action)) ? 0 : DELAYS[speed];
  }
}
