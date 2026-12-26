package kz.snake2048.assistant;

/**
 * Screen coordinates for the two portrait docks, outside the calibrated game and native controls.
 */
final class OverlayLayout {
  static final class Bounds {
    final int left, top, width, height;

    Bounds(int left, int top, int width, int height) {
      this.left = left;
      this.top = top;
      this.width = Math.max(1, width);
      this.height = Math.max(0, height);
    }
  }

  final Bounds upper, lower;

  private OverlayLayout(Bounds upper, Bounds lower) {
    this.upper = upper;
    this.lower = lower;
  }

  static OverlayLayout place(
      int width,
      int height,
      int insetLeft,
      int insetTop,
      int insetRight,
      int insetBottom,
      int boardLeft,
      int boardTop,
      int boardRight,
      int boardBottom,
      int undoX,
      int undoY,
      float density) {
    int gap = Math.max(4, Math.round(5 * density));
    int left = Math.max(insetLeft + gap, boardLeft);
    int right = Math.min(width - insetRight - gap, boardRight);
    int top = insetTop + gap;
    // Androbaby's score, Home, Undo and New Game occupy the band above the board.
    int upperEnd = Math.max(top, boardTop - Math.round(128 * density) - gap);
    if (undoX >= left && undoX < right && undoY >= top && undoY < boardTop)
      upperEnd = Math.max(top, Math.min(upperEnd, undoY - Math.round(32 * density) - gap));
    int upperHeight = Math.min(Math.round(152 * density), upperEnd - top);
    int lowerStart = boardBottom + gap;
    if (undoX >= left && undoX < right && undoY >= boardBottom)
      lowerStart = Math.max(lowerStart, undoY + Math.round(32 * density) + gap);
    int end = height - insetBottom - gap;
    int lowerHeight = Math.max(0, Math.min(Math.round(196 * density), end - lowerStart));
    return new OverlayLayout(
        new Bounds(left, top + (upperEnd - top - upperHeight) / 2, right - left, upperHeight),
        new Bounds(
            left,
            lowerStart + Math.max(0, end - lowerStart - lowerHeight) / 2,
            right - left,
            lowerHeight));
  }
}
