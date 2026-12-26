import kz.snake2048.assistant.NativeSolver;

/** Exercises the exact Android Java -> Rust JNI boundary using the host JVM. */
public final class JniSmoke {
  public static void main(String[] args) {
    String board = "[0,0,0,0,0,0,0,0,0,0,0,0,16,8,4,2]";
    String request = "{\"tiles\":" + board + ",\"depth\":2,\"beam_width\":128}";
    String result = NativeSolver.solve(request);
    check(result.matches(".*\"action\":\"(UP|DOWN|LEFT|RIGHT)\".*"), result);
    check(NativeSolver.solve("{}").contains("error"), "missing tiles must fail");
    check(
        NativeSolver.solve(request.replace("16,8", "3,8")).contains("error"),
        "invalid tile must fail");
    check(
        NativeSolver.solve(request.replace("128", "0")).contains("error"),
        "invalid width must fail");
    String session =
        request.substring(0, request.length() - 1) + ",\"can_undo\":true,\"allow_reroll\":true}";
    check(NativeSolver.session("reset").equals("{}"), "reset");
    check(!NativeSolver.session(session).contains("error"), "first session decision");
    check(
        NativeSolver.session(session).contains("error"),
        "unchanged board must fail transition validation");
    NativeSolver.session("reset");
    check(!NativeSolver.session(session).contains("error"), "session must recover after reset");
    NativeSolver.session("reset");
    String defaults =
        NativeSolver.session("{\"tiles\":" + board + ",\"can_undo\":false,\"allow_reroll\":true}");
    check(defaults.contains("\"depth\":3"), "desktop search defaults: " + defaults);
    check(defaults.contains("\"observed_tiles\":" + board), "verified observed board");
    check(
        defaults.contains("\"strategy_info\":{") && defaults.contains("\"activity\":"),
        "committed strategy metadata");
    NativeSolver.session("reset");
    String terminal =
        NativeSolver.session("{\"terminal\":true,\"can_undo\":true,\"allow_reroll\":true}");
    check(
        terminal.contains("\"observed_tiles\":null") && terminal.contains("\"strategy_info\":null"),
        "hidden terminal board must not invent snapshot metadata");
    System.out.println("JNI smoke: 12 checks passed");
  }

  private static void check(boolean condition, String detail) {
    if (!condition) throw new AssertionError(detail);
  }
}
