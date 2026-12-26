package kz.snake2048.assistant;

import java.util.Arrays;
import java.util.Locale;
import java.util.TreeMap;

/** Active time and first verified arrivals. The caller supplies monotonic milliseconds. */
final class GameProgress {
  private static final int[] SNAKE = {12, 13, 14, 15, 11, 10, 9, 8, 4, 5, 6, 7, 3, 2, 1, 0};
  long accumulatedMs;
  private long startedAt = -1;
  int highestSeen;
  boolean snakeSeen;
  Long snakeFinishedMs;
  int[] lastBoard;
  final TreeMap<Integer, Long> milestones = new TreeMap<>();

  long elapsed(long now) {
    return accumulatedMs + (startedAt < 0 ? 0 : Math.max(0, now - startedAt));
  }

  void start(long now) {
    if (startedAt < 0) startedAt = now;
  }

  void stop(long now) {
    accumulatedMs = elapsed(now);
    startedAt = -1;
  }

  boolean running() {
    return startedAt >= 0;
  }

  /** Attach to an existing external game without inventing historical arrival times. */
  void attach(int[] board, long now) {
    if (lastBoard == null || (!Arrays.equals(lastBoard, board) && freshBoard(board))) {
      reset(board);
      start(now);
    } else if (!Arrays.equals(lastBoard, board)) {
      // Manual play while paused has no measured arrival time.
      highestSeen = Math.max(highestSeen, maximum(board));
      snakeSeen |= idealSnake(board);
    }
    lastBoard = board.clone();
  }

  void reset(int[] board) {
    accumulatedMs = 0;
    startedAt = -1;
    milestones.clear();
    snakeFinishedMs = null;
    highestSeen = board == null ? 0 : maximum(board);
    snakeSeen = board != null && idealSnake(board);
    lastBoard = board == null ? null : board.clone();
  }

  void observe(int[] board, long seenAt) {
    if (!running()) return;
    long time = elapsed(seenAt);
    int highest = maximum(board);
    for (long tile = Math.max(2048L, (long) highestSeen * 2); tile <= highest; tile *= 2)
      milestones.putIfAbsent((int) tile, time);
    highestSeen = Math.max(highestSeen, highest);
    if (!snakeSeen && idealSnake(board)) {
      snakeFinishedMs = time;
      snakeSeen = true;
    }
    lastBoard = board.clone();
  }

  String milestoneText() {
    StringBuilder text = new StringBuilder();
    for (long tile = 2048; tile <= Math.max(131072, highestSeen); tile *= 2) {
      Long time = milestones.get((int) tile);
      text.append(String.format(Locale.ROOT, "%7d   %s\n", tile, display(time)));
    }
    return text.append("\nIdeal snake   ").append(display(snakeFinishedMs)).toString();
  }

  static String display(Long milliseconds) {
    if (milliseconds == null) return "--:--";
    long seconds = Math.max(0, milliseconds) / 1000;
    return seconds < 3600
        ? String.format(Locale.ROOT, "%02d:%02d", seconds / 60, seconds % 60)
        : String.format(
            Locale.ROOT, "%d:%02d:%02d", seconds / 3600, seconds / 60 % 60, seconds % 60);
  }

  static boolean idealSnake(int[] board) {
    long largest = board[SNAKE[0]];
    if (largest < 65536) return false;
    for (int i = 0; i < 16; i++) if (board[SNAKE[i]] != largest >> i) return false;
    return true;
  }

  private static int maximum(int[] board) {
    return Arrays.stream(board).max().orElse(0);
  }

  static boolean freshBoard(int[] board) {
    return Arrays.stream(board).filter(tile -> tile != 0).count() <= 2 && maximum(board) <= 4;
  }
}
