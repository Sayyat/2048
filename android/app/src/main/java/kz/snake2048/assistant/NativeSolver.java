package kz.snake2048.assistant;

public final class NativeSolver {
  static {
    System.loadLibrary("snake2048_android");
  }

  private NativeSolver() {}

  public static native String solve(String input);

  public static native String session(String input);
}
