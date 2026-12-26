package kz.snake2048.assistant;

final class ScreenMarkers {
  private ScreenMarkers() {}

  static String overlay(String text) {
    String letters = text.replaceAll("[^a-zA-Z]", "").toLowerCase(java.util.Locale.ROOT);
    if (letters.contains("taptocontinue")
        || letters.contains("youwin")
        || letters.contains("youwon")) return "WIN";
    if (letters.contains("gameover")) return "GAME_OVER";
    return null;
  }
}
