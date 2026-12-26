package kz.snake2048.assistant;

import android.content.SharedPreferences;
import android.graphics.Rect;

final class Calibration {
  final Rect board;
  final int undoX, undoY, width, height;

  Calibration(Rect b, int ux, int uy, int w, int h) {
    board = new Rect(b);
    undoX = ux;
    undoY = uy;
    width = w;
    height = h;
  }

  boolean valid(int w, int h) {
    return w == width
        && h == height
        && board.left >= 0
        && board.top >= 0
        && board.right <= w
        && board.bottom <= h
        && board.width() >= 160
        && board.height() >= 160
        && Math.abs(board.width() - board.height()) < board.width() * 0.12;
  }

  void save(SharedPreferences p) {
    p.edit()
        .putInt("left", board.left)
        .putInt("top", board.top)
        .putInt("right", board.right)
        .putInt("bottom", board.bottom)
        .putInt("undoX", undoX)
        .putInt("undoY", undoY)
        .putInt("width", width)
        .putInt("height", height)
        .apply();
  }

  static Calibration load(SharedPreferences p) {
    return new Calibration(
        new Rect(
            p.getInt("left", 0), p.getInt("top", 0), p.getInt("right", 0), p.getInt("bottom", 0)),
        p.getInt("undoX", -1),
        p.getInt("undoY", -1),
        p.getInt("width", 0),
        p.getInt("height", 0));
  }
}
