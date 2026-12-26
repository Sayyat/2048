package kz.snake2048.assistant;

import java.util.*;

/** Deduplicate overlapping OCR detections, never duplicate digit strings by guess. */
final class TileTokens {
  static final class Token {
    final String text;
    final int left, top, right, bottom;

    Token(String s, int l, int t, int r, int b) {
      text = s;
      left = l;
      top = t;
      right = r;
      bottom = b;
    }

    long area() {
      return Math.max(0, right - left) * (long) Math.max(0, bottom - top);
    }
  }

  static String digits(List<Token> input) {
    input = new ArrayList<>(input);
    input.sort(Comparator.comparingInt((Token t) -> t.text.length()).reversed());
    List<Token> unique = new ArrayList<>();
    for (Token token : input) {
      boolean duplicate = false;
      for (Token old : unique) {
        long intersection =
            Math.max(0, Math.min(old.right, token.right) - Math.max(old.left, token.left))
                * (long)
                    Math.max(0, Math.min(old.bottom, token.bottom) - Math.max(old.top, token.top));
        long smaller = Math.min(old.area(), token.area());
        if (smaller > 0 && intersection * 10 >= smaller * 7) {
          if (!old.text.equals(token.text) && !fragmentOf(token, old))
            throw new IllegalArgumentException("Conflicting overlapping OCR digits");
          duplicate = true;
          break;
        }
      }
      if (!duplicate) unique.add(token);
    }
    unique.sort(Comparator.comparingInt(t -> t.left));
    StringBuilder out = new StringBuilder();
    for (Token t : unique) out.append(t.text.replaceAll("\\s+", ""));
    return out.toString();
  }

  private static boolean fragmentOf(Token part, Token full) {
    if (!full.text.matches("[0-9]+")
        || !part.text.matches("[0-9]+")
        || part.text.length() >= full.text.length()) return false;
    float width = (full.right - full.left) / (float) full.text.length();
    float height = full.bottom - full.top;
    if (Math.abs(part.top - full.top) > height * 0.2f
        || Math.abs(part.bottom - full.bottom) > height * 0.2f) return false;
    for (int i = 0; i + part.text.length() <= full.text.length(); i++) {
      if (full.text.startsWith(part.text, i)
          && Math.abs(part.left - (full.left + i * width)) <= width * 0.4f
          && Math.abs(part.right - (full.left + (i + part.text.length()) * width)) <= width * 0.4f)
        return true;
    }
    return false;
  }
}
