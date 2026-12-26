package kz.snake2048.assistant;

import org.json.JSONObject;

/** Presentation of the native snapshot; no policy or guessed merge targets. */
final class StrategyView {
  static final int ACCENT = 0xFF0F766E;

  static String goal(JSONObject info, int[] board) {
    if (info == null) return "";
    String activity = info.optString("activity");
    if (activity.equals("Finishing tail") || activity.equals("Complete")) return "Ideal snake";
    long result = info.optLong("result");
    if (result <= 0) return "";
    int cell = target(info, board);
    long value = cell < 0 ? 0 : board[cell];
    if (value == 0) return "→ " + result;
    return value * 2 == result ? value + " + " + value + " → " + result : value + " → " + result;
  }

  static int target(JSONObject info, int[] board) {
    if (info == null || board == null || info.isNull("target")) return -1;
    int cell = info.optInt("target", -1);
    return cell >= 0 && cell < 16 && board[cell] > 0 ? cell : -1;
  }

  static String arrow(String action) {
    switch (action) {
      case "UP":
        return "↑";
      case "DOWN":
        return "↓";
      case "LEFT":
        return "←";
      case "RIGHT":
        return "→";
      case "UNDO":
        return "↶";
      default:
        return "";
    }
  }
}
