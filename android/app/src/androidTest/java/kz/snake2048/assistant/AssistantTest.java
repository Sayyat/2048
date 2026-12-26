package kz.snake2048.assistant;

import static org.junit.Assert.*;

import android.app.*;
import android.content.*;
import android.graphics.*;
import android.os.*;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.concurrent.*;
import org.json.*;
import org.junit.*;
import org.junit.runner.RunWith;

@RunWith(AndroidJUnit4.class)
public class AssistantTest {
  private final Instrumentation instrumentation = InstrumentationRegistry.getInstrumentation();

  @Test
  public void strategySnapshotUsesActualEndpointAndKeepsSpawnValues() throws Exception {
    int[] board = new int[16];
    board[9] = 32;
    JSONObject info =
        new JSONObject().put("target", 9).put("result", 64).put("activity", "Building pair");
    assertEquals("32 + 32 → 64", StrategyView.goal(info, board));
    info.put("result", 128);
    assertEquals("32 → 128", StrategyView.goal(info, board));
    assertEquals(9, StrategyView.target(info, board));
    info.put("activity", "Finishing tail").put("target", JSONObject.NULL);
    assertEquals("Ideal snake", StrategyView.goal(info, board));
    assertEquals(-1, StrategyView.target(info, board));
    assertEquals("", StrategyView.goal(null, null));
    JSONArray plans = new JSONArray("[{\"cell\":9,\"tile\":2},{\"cell\":9,\"tile\":4}]");
    instrumentation.runOnMainSync(
        () -> {
          PlanGrid grid = new PlanGrid(instrumentation.getTargetContext());
          grid.showTarget(9, plans);
          assertEquals("2/4", grid.labels()[9]);
          grid.showTarget(-1, plans);
          assertEquals("2/4", grid.labels()[9]);
        });
  }

  @Test
  public void jniAndScreenTransitionValidation() throws Exception {
    String request =
        "{\"tiles\":[0,0,0,0,0,0,0,0,0,0,0,0,16,8,4,2],\"depth\":2,\"beam_width\":128}";
    JSONObject reply = new JSONObject(NativeSolver.solve(request));
    assertFalse(reply.has("error"));
    assertNotEquals("STOP", reply.getString("action"));
    NativeSolver.session("reset");
    String session =
        request.substring(0, request.length() - 1) + ",\"can_undo\":true,\"allow_reroll\":true}";
    assertFalse(new JSONObject(NativeSolver.session(session)).has("error"));
    assertTrue(new JSONObject(NativeSolver.session(session)).has("error"));
  }

  @Test
  public void recognizesRenderedTiles() throws Exception {
    int[] values = {2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 0, 0};
    Bitmap screen = Bitmap.createBitmap(800, 800, Bitmap.Config.ARGB_8888);
    FixtureActivity.drawBoard(new Canvas(screen), 800, 800, values);
    CountDownLatch latch = new CountDownLatch(1);
    int[][] found = new int[1][];
    String[] error = new String[1];
    BoardReader[] reader = new BoardReader[1];
    instrumentation.runOnMainSync(
        () -> {
          reader[0] = new BoardReader();
          reader[0].read(
              screen,
              new Calibration(new Rect(0, 0, 800, 800), -1, -1, 800, 800),
              (tiles, e) -> {
                found[0] = tiles;
                error[0] = e;
                latch.countDown();
              });
        });
    assertTrue(latch.await(90, TimeUnit.SECONDS));
    assertNull(error[0]);
    assertArrayEquals(values, found[0]);
    instrumentation.runOnMainSync(() -> reader[0].close());
  }

  @Test
  public void detectsGameOverWithoutGuessingCoveredTiles() throws Exception {
    int[] values = {
      2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536
    };
    Bitmap screen = Bitmap.createBitmap(800, 800, Bitmap.Config.ARGB_8888);
    Canvas canvas = new Canvas(screen);
    FixtureActivity.drawBoard(canvas, 800, 800, values);
    Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    paint.setColor(0x55FFFFFF);
    canvas.drawRect(0, 0, 800, 800, paint);
    paint.setColor(Color.DKGRAY);
    paint.setTypeface(Typeface.create("sans-serif", Typeface.BOLD));
    paint.setTextAlign(Paint.Align.CENTER);
    paint.setTextSize(95);
    canvas.drawText("Game Over!", 400, 440, paint);
    CountDownLatch latch = new CountDownLatch(1);
    String[] error = new String[1];
    BoardReader[] reader = new BoardReader[1];
    instrumentation.runOnMainSync(
        () -> {
          reader[0] = new BoardReader();
          reader[0].read(
              screen,
              new Calibration(new Rect(0, 0, 800, 800), -1, -1, 800, 800),
              (tiles, e) -> {
                error[0] = e;
                latch.countDown();
              });
        });
    assertTrue(latch.await(90, TimeUnit.SECONDS));
    assertEquals("GAME_OVER", error[0]);
    instrumentation.runOnMainSync(() -> reader[0].close());
  }

  @Test
  public void accessibilityScreenshotSwipeAndStop() throws Exception {
    Context context = instrumentation.getTargetContext();
    String originalServices = shell("settings get secure enabled_accessibility_services").trim();
    String originalEnabled = shell("settings get secure accessibility_enabled").trim();
    boolean manualService =
        Boolean.parseBoolean(
            InstrumentationRegistry.getArguments().getString("manualService", "false"));
    if (manualService)
      assertTrue(
          "Enable 2048 Snake Assistant in Accessibility first",
          originalServices.contains(context.getPackageName() + "/"));
    java.util.Map<String, ?> originalPreferences =
        new java.util.HashMap<>(context.getSharedPreferences("bot", 0).getAll());
    Intent intent =
        new Intent(context, FixtureActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
    FixtureActivity activity = (FixtureActivity) instrumentation.startActivitySync(intent);
    instrumentation.waitForIdleSync();
    try {
      context
          .getSharedPreferences("bot", 0)
          .edit()
          .putString("target", context.getPackageName())
          .putBoolean("verified", true)
          .putBoolean("reroll", true)
          .commit();
      String services =
          originalServices.equals("null") || originalServices.isEmpty()
              ? ""
              : originalServices + ":";
      if (!manualService)
        shell(
            "settings put secure enabled_accessibility_services "
                + services
                + context.getPackageName()
                + "/.BotService");
      if (!manualService) shell("settings put secure accessibility_enabled 1");
      long deadline = SystemClock.uptimeMillis() + 30000;
      while (BotService.getInstance() == null && SystemClock.uptimeMillis() < deadline)
        SystemClock.sleep(100);
      assertNotNull("service did not connect", BotService.getInstance());
      instrumentation.runOnMainSync(
          () -> {
            int[] pos = new int[2];
            activity.boardView.getLocationOnScreen(pos);
            int[] undo = new int[2];
            activity.undo.getLocationOnScreen(undo);
            android.util.DisplayMetrics dm = new android.util.DisplayMetrics();
            activity.getWindowManager().getDefaultDisplay().getRealMetrics(dm);
            new Calibration(
                    new Rect(
                        pos[0],
                        pos[1],
                        pos[0] + activity.boardView.getWidth(),
                        pos[1] + activity.boardView.getHeight()),
                    undo[0] + activity.undo.getWidth() / 2,
                    undo[1] + activity.undo.getHeight() / 2,
                    dm.widthPixels,
                    dm.heightPixels)
                .save(context.getSharedPreferences("bot", 0));
            BotService.getInstance().startBot();
          });
      deadline = SystemClock.uptimeMillis() + 120000;
      while (activity.moveCount < 5 && SystemClock.uptimeMillis() < deadline)
        SystemClock.sleep(200);
      assertTrue(
          "expected at least five verified swipes, got " + activity.moveCount,
          activity.moveCount >= 5);
      instrumentation.runOnMainSync(() -> BotService.getInstance().pause("Instrumentation stop"));
      SystemClock.sleep(800);
      int stopped = activity.moveCount;
      SystemClock.sleep(1800);
      assertEquals(stopped, activity.moveCount);
    } finally {
      if (BotService.getInstance() != null)
        instrumentation.runOnMainSync(() -> BotService.getInstance().pause("Test finished"));
      instrumentation.runOnMainSync(activity::finish);
      if (!manualService) {
        restoreSetting("enabled_accessibility_services", originalServices);
        restoreSetting("accessibility_enabled", originalEnabled);
      }
      android.content.SharedPreferences.Editor editor =
          context.getSharedPreferences("bot", 0).edit().clear();
      for (java.util.Map.Entry<String, ?> entry : originalPreferences.entrySet()) {
        Object value = entry.getValue();
        if (value instanceof String) editor.putString(entry.getKey(), (String) value);
        else if (value instanceof Boolean) editor.putBoolean(entry.getKey(), (Boolean) value);
        else if (value instanceof Integer) editor.putInt(entry.getKey(), (Integer) value);
      }
      editor.commit();
    }
  }

  private void restoreSetting(String key, String value) throws Exception {
    shell(
        value.equals("null")
            ? "settings delete secure " + key
            : "settings put secure " + key + " '" + value + "'");
  }

  private String shell(String command) throws Exception {
    try (ParcelFileDescriptor descriptor =
            instrumentation
                .getUiAutomation(UiAutomation.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES)
                .executeShellCommand(command);
        java.io.InputStream in = new ParcelFileDescriptor.AutoCloseInputStream(descriptor)) {
      return new String(in.readAllBytes(), java.nio.charset.StandardCharsets.UTF_8);
    }
  }
}
