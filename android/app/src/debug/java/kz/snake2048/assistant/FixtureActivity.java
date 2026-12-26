package kz.snake2048.assistant;

import android.app.Activity;
import android.graphics.*;
import android.os.*;
import android.view.*;
import android.widget.*;
import java.util.*;
import org.json.*;

/** Controlled Apex integration board; never edits the Androbaby game or save. */
public final class FixtureActivity extends Activity {
  BoardView boardView;
  Button undo;
  volatile int moveCount;
  private int undoCount, continueTaps, blockedSwipes;
  private int[] before;
  int[] values = {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 2, 0};
  private final List<String> actions = new ArrayList<>();
  private final List<Long> actionTimes = new ArrayList<>();
  private long testStartedAt;
  private boolean sawRepair;
  private JSONObject selectedPlan;
  private int offeredTwos, offeredFours;
  private boolean selectedAlternative;
  private final Handler handler = new Handler(Looper.getMainLooper());
  private Map<String, ?> savedPreferences;
  private boolean testFinished, winVisible, winDismissed, winShown, stopping;
  private long deadline, winShownAt, winDismissedAt;
  private String scenario;
  private long firstStepElapsed;
  private boolean resumedStep, pausedTimeStable;
  private int testedSpeed;
  private JSONObject previewStrategy;
  private JSONObject calibrationResult;
  private int benchmarkMoves;
  private TextView heading;

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    scenario = getIntent().getStringExtra("scenario");
    if (scenario == null) scenario = "step";
    benchmarkMoves = Math.max(2, Math.min(1000, getIntent().getIntExtra("benchmarkMoves", 20)));
    if (scenario.equals("terminal") || scenario.equals("final-four"))
      values =
          new int[] {
            4, 4, 16, 32, 512, 256, 128, 64, 1024, 2048, 4096, 8192, 131072, 65536, 32768, 16384
          };
    if (scenario.equals("terminal")) values[7] = 16;
    if (scenario.equals("strategy"))
      values =
          new int[] {
            2, 0, 4, 8, 128, 32, 16, 2, 256, 1024, 4096, 8192, 131072, 65536, 32768, 16384
          };
    if (scenario.startsWith("roomy"))
      values = new int[] {0, 0, 2, 2, 0, 4, 4, 2, 4, 8, 16, 16, 1024, 512, 256, 128};
    if (scenario.equals("win"))
      values = new int[] {2, 4, 8, 16, 32, 64, 128, 256, 512, 16, 32, 64, 1024, 1024, 4, 2};
    LinearLayout root = new LinearLayout(this);
    root.setOrientation(LinearLayout.VERTICAL);
    root.setBackgroundColor(Color.WHITE);
    heading = new TextView(this);
    heading.setText("Apex integration fixture / " + scenario);
    root.addView(heading, new LinearLayout.LayoutParams(-1, dp(250)));
    boardView = new BoardView();
    root.addView(
        boardView,
        new LinearLayout.LayoutParams(-1, getResources().getDisplayMetrics().widthPixels));
    undo = new Button(this);
    undo.setText("Undo");
    undo.setOnClickListener(
        v -> {
          if (before != null) {
            values = before.clone();
            before = null;
            undoCount++;
            actions.add("UNDO");
            actionTimes.add(SystemClock.elapsedRealtime());
            boardView.invalidate();
          }
        });
    root.addView(undo, new LinearLayout.LayoutParams(-1, dp(48)));
    setContentView(root);
    if (getIntent().getBooleanExtra("selfTest", false))
      boardView.postDelayed(this::beginSelfTest, 1000);
  }

  private void beginSelfTest() {
    android.content.SharedPreferences prefs = getSharedPreferences("bot", MODE_PRIVATE);
    savedPreferences = new HashMap<>(prefs.getAll());
    testedSpeed = getIntent().getIntExtra("speed", prefs.getInt("speed", 3));
    BotService service = BotService.getInstance();
    if (service == null) {
      finishTest("FAIL: Accessibility service not connected");
      return;
    }
    int[] pos = new int[2], button = new int[2];
    boardView.getLocationOnScreen(pos);
    undo.getLocationOnScreen(button);
    android.util.DisplayMetrics dm = new android.util.DisplayMetrics();
    getWindowManager().getDefaultDisplay().getRealMetrics(dm);
    prefs
        .edit()
        .putString("target", getPackageName())
        .putBoolean("verified", true)
        .putBoolean("reroll", true)
        .putInt("speed", testedSpeed)
        .commit();
    new Calibration(
            new Rect(pos[0], pos[1], pos[0] + boardView.getWidth(), pos[1] + boardView.getHeight()),
            button[0] + undo.getWidth() / 2,
            button[1] + undo.getHeight() / 2,
            dm.widthPixels,
            dm.heightPixels)
        .save(prefs);
    service.useVisualCacheForFixture(getIntent().getBooleanExtra("visualCache", true));
    service.useCaptureForFixture(getIntent().getStringExtra("captureSource"));
    service.showPanel();
    deadline =
        SystemClock.uptimeMillis()
            + (scenario.equals("speed") ? Math.max(90000L, benchmarkMoves * 2000L) : 90000L);
    testStartedAt = SystemClock.elapsedRealtime();
    if (scenario.equals("panel")) {
      int[] masks = {0, 1, 3, 2, 1, 3, 2, 0, 3, 2, 0, 1, 2, 0, 1, 3};
      String[] expected = {
        "", "2", "2/4", "4", "2", "2/4", "4", "", "2/4", "4", "", "2", "4", "", "2", "2/4"
      };
      JSONArray preview = new JSONArray();
      try {
        for (int cell = 0; cell < 16; cell++) {
          if ((masks[cell] & 1) != 0)
            preview.put(new JSONObject().put("cell", cell).put("tile", 2));
          if ((masks[cell] & 2) != 0)
            preview.put(new JSONObject().put("cell", cell).put("tile", 4));
        }
      } catch (JSONException e) {
        throw new IllegalStateException(e);
      }
      service.displayPlans(preview);
      finishTest(
          Arrays.equals(expected, service.planLabels())
              ? "PASS: four-state 4x4 plan grid / preview"
              : "FAIL: plan grid labels");
      return;
    }
    if (scenario.equals("calibration")) {
      service.calibrate();
      handler.postDelayed(this::checkTest, 200);
      return;
    }
    if (scenario.equals("stop")
        || scenario.equals("speed")
        || scenario.equals("repair")
        || (scenario.equals("final-four")
            && getIntent().getBooleanExtra("continuousTerminalRetry", false))
        || scenario.equals("capture-stop")) service.startBot();
    else service.startStep();
    handler.postDelayed(this::checkTest, 200);
  }

  private void checkTest() {
    if (testFinished || stopping) return;
    BotService service = BotService.getInstance();
    if (scenario.equals("capture-stop")
        && moveCount >= 2
        && service != null
        && service.isRunning()) {
      stopping = true;
      stopService(new android.content.Intent(this, ScreenCaptureService.class));
      handler.postDelayed(
          () -> {
            int moves = moveCount, undos = undoCount;
            handler.postDelayed(
                () ->
                    finishTest(
                        !service.isRunning()
                                && ScreenCaptureService.getInstance() == null
                                && moveCount == moves
                                && undoCount == undos
                            ? "PASS: stopping screen stream pauses bot; no later actions"
                            : "FAIL: screen stream stop"),
                1800);
          },
          650);
      return;
    }
    if (scenario.equals("calibration")) {
      android.content.SharedPreferences prefs = getSharedPreferences("bot", MODE_PRIVATE);
      if (prefs.getInt("left", -1) == 100
          && prefs.getInt("top", -1) == 900
          && prefs.getInt("right", -1) == 1000
          && prefs.getInt("bottom", -1) == 1800
          && prefs.getInt("undoX", -1) == 540
          && prefs.getInt("undoY", -1) == 1886) {
        try {
          calibrationResult =
              new JSONObject()
                  .put("left", 100)
                  .put("top", 900)
                  .put("right", 1000)
                  .put("bottom", 1800)
                  .put("undoX", 540)
                  .put("undoY", 1886);
        } catch (JSONException e) {
          throw new IllegalStateException(e);
        }
        finishTest(
            moveCount == 0 && undoCount == 0
                ? "PASS: calibration stores exact physical screen coordinates; zero game actions"
                : "FAIL: game action during calibration");
        return;
      }
    }
    if ((scenario.equals("stop") && moveCount >= 2)
        || (scenario.equals("speed") && moveCount + undoCount >= benchmarkMoves)
        || (scenario.equals("repair")
            && moveCount >= 3
            && Arrays.stream(values).max().orElse(0) >= 8)) {
      stopping = true;
      service.pause("Fixture Stop");
      handler.postDelayed(
          () -> {
            int m = moveCount, u = undoCount;
            handler.postDelayed(
                () ->
                    finishTest(
                        m == moveCount
                                && u == undoCount
                                && (!scenario.equals("repair") || (sawRepair && u == 0))
                            ? (scenario.equals("repair")
                                ? "PASS: 2-to-4-to-8 repair route, zero Undo"
                                : "PASS: continuous Apex actions verified; Stop cancels further"
                                    + " actions")
                            : "FAIL: actions after Stop"),
                1800);
          },
          650);
      return;
    }
    if (service != null && !service.isRunning() && moveCount > 0) {
      if (scenario.equals("strategy")) {
        stopping = true;
        try {
          JSONObject status =
              new JSONObject(
                  new String(
                      java.nio.file.Files.readAllBytes(
                          new java.io.File(getFilesDir(), "session-status.json").toPath()),
                      java.nio.charset.StandardCharsets.UTF_8));
          previewStrategy = status.optJSONObject("strategyInfo");
        } catch (Exception ignored) {
        }
        boolean valid =
            stepVerified()
                && previewStrategy != null
                && StrategyView.target(previewStrategy, values) >= 0;
        handler.postDelayed(
            () ->
                finishTest(
                    valid
                        ? "PASS: committed target on verified board; Step stops"
                        : "FAIL: committed strategy target"),
            10000);
        return;
      }
      if (scenario.equals("resume")) {
        if (!resumedStep) {
          resumedStep = true;
          firstStepElapsed = progressReport().optLong("elapsedMs", -1);
          stopping = true;
          handler.postDelayed(
              () -> {
                pausedTimeStable =
                    firstStepElapsed >= 0
                        && progressReport().optLong("elapsedMs", -2) == firstStepElapsed;
                stopping = false;
                service.startStep();
                handler.postDelayed(this::checkTest, 200);
              },
              1600);
          return;
        }
        finishTest(
            moveCount == 2
                    && pausedTimeStable
                    && stepVerified()
                    && progressReport().optLong("elapsedMs") > firstStepElapsed
                ? "PASS: Step resume preserves active time; paused time is excluded"
                : "FAIL: timer resume");
        return;
      }
      if (scenario.equals("final-four")) {
        int[] ideal = {
          4, 8, 16, 32, 512, 256, 128, 64, 1024, 2048, 4096, 8192, 131072, 65536, 32768, 16384
        };
        finishTest(
            Arrays.equals(values, ideal)
                    && moveCount == 3
                    && undoCount == 2
                    && progressReport().has("snakeFinishedMs")
                ? "PASS: final 2 retried twice; observed 4 completes full snake"
                : "FAIL: final four completion");
        return;
      }
      if (scenario.equals("terminal")) {
        boolean pass = moveCount == 1 && undoCount == 0 && isTerminal();
        try {
          JSONObject status =
              new JSONObject(
                  new String(
                      java.nio.file.Files.readAllBytes(
                          new java.io.File(getFilesDir(), "session-status.json").toPath()),
                      java.nio.charset.StandardCharsets.UTF_8));
          JSONObject escape = status.optJSONObject("escape");
          pass &=
              status.optString("message").contains("No rescue")
                  && escape != null
                  && escape.optInt("outcomes") == 4
                  && escape.optInt("surviving_outcomes") == 0;
        } catch (Exception e) {
          pass = false;
        }
        finishTest(
            pass
                ? "PASS: Apex checked 4 terminal outcomes; zero Undo"
                : "FAIL: terminal certificate");
        return;
      }
      if (scenario.equals("win")) {
        finishTest(
            winDismissed
                    && continueTaps > 0
                    && blockedSwipes == 0
                    && winDismissedAt - winShownAt >= 8000
                    && moveCount == 1
                ? "PASS: Apex waits for win screen then verifies one accepted turn"
                : "FAIL: win continuation");
        return;
      }
      int m = moveCount, u = undoCount;
      handler.postDelayed(
          () ->
              finishTest(
                  m == 1
                          && u == 0
                          && moveCount == m
                          && undoCount == u
                          && stepVerified()
                          && ((scenario.startsWith("plans") || scenario.startsWith("roomy"))
                              ? selectedAlternative && offeredTwos > 0 && offeredFours > 0
                              : Arrays.stream(values).anyMatch(value -> value == 2))
                      ? ((scenario.startsWith("plans") || scenario.startsWith("roomy"))
                          ? "PASS: non-primary planned spawn accepted; Step stops, zero Undo"
                          : "PASS: useful 2 accepted without Undo; Step stops")
                      : "FAIL: accepted Step counts"),
          1200);
      return;
    }
    if (SystemClock.uptimeMillis() >= deadline) {
      finishTest("FAIL: timeout moves=" + moveCount + " undos=" + undoCount);
      return;
    }
    handler.postDelayed(this::checkTest, 150);
  }

  private boolean stepVerified() {
    try {
      JSONObject status =
          new JSONObject(
              new String(
                  java.nio.file.Files.readAllBytes(
                      new java.io.File(getFilesDir(), "session-status.json").toPath()),
                  java.nio.charset.StandardCharsets.UTF_8));
      return status.optString("message").contains("Step verified")
          && (!scenario.startsWith("roomy")
              || (offeredTwos >= 6
                  && offeredFours >= 6
                  && !status.optString("action").equals("UP")));
    } catch (Exception e) {
      return false;
    }
  }

  private void finishTest(String result) {
    if (testFinished) return;
    testFinished = true;
    BotService service = BotService.getInstance();
    if (service != null) service.pause(result);
    if (savedPreferences != null) {
      android.content.SharedPreferences.Editor editor =
          getSharedPreferences("bot", MODE_PRIVATE).edit().clear();
      for (Map.Entry<String, ?> e : savedPreferences.entrySet()) {
        Object v = e.getValue();
        if (v instanceof String) editor.putString(e.getKey(), (String) v);
        else if (v instanceof Integer) editor.putInt(e.getKey(), (Integer) v);
        else if (v instanceof Boolean) editor.putBoolean(e.getKey(), (Boolean) v);
        else if (v instanceof Long) editor.putLong(e.getKey(), (Long) v);
        else if (v instanceof Float) editor.putFloat(e.getKey(), (Float) v);
      }
      editor.commit();
    }
    heading.setText(
        result
            + "\nMoves "
            + moveCount
            + "; Undo "
            + undoCount
            + "\nOriginal calibration restored.");
    try {
      JSONObject report =
          new JSONObject()
              .put("strategy", "apex")
              .put("progress", progressReport())
              .put("scenario", scenario)
              .put("speed", testedSpeed)
              .put("benchmarkMoves", benchmarkMoves)
              .put(
                  "continuousTerminalRetry",
                  getIntent().getBooleanExtra("continuousTerminalRetry", false))
              .put(
                  "spawnPattern",
                  scenario.equals("speed") && benchmarkMoves > 100
                      ? "accepted 2/4 plans; opposite tile every tenth physical swipe"
                      : "scenario default")
              .put("visualCache", getIntent().getBooleanExtra("visualCache", true))
              .put("performance", service == null ? null : service.performanceSnapshot())
              .put("strategyInfo", previewStrategy)
              .put("calibration", calibrationResult)
              .put("result", result)
              .put("moves", moveCount)
              .put("undos", undoCount)
              .put("actions", new JSONArray(actions))
              .put("actionTimesMs", new JSONArray(actionTimes))
              .put("elapsedMs", SystemClock.elapsedRealtime() - testStartedAt)
              .put("sawRepair", sawRepair)
              .put("offeredTwos", offeredTwos)
              .put("offeredFours", offeredFours)
              .put("selectedPlan", selectedPlan)
              .put("selectedAlternative", selectedAlternative)
              .put(
                  "gridLabels",
                  new JSONArray(service == null ? new String[0] : service.planLabels()))
              .put("tiles", new JSONArray(values))
              .put("continueTaps", continueTaps)
              .put("blockedSwipes", blockedSwipes)
              .put("winWaitMs", winDismissedAt - winShownAt);
      try (java.io.FileOutputStream out =
          openFileOutput("apex-" + scenario + "-test.json", MODE_PRIVATE)) {
        out.write(report.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));
      }
    } catch (Exception e) {
      throw new IllegalStateException(e);
    }
  }

  private JSONObject progressReport() {
    try {
      return new JSONObject(
          getSharedPreferences("progress", MODE_PRIVATE).getString(getPackageName(), "{}"));
    } catch (JSONException e) {
      return new JSONObject();
    }
  }

  @Override
  protected void onDestroy() {
    if (savedPreferences != null && !testFinished) finishTest("FAIL: interrupted");
    super.onDestroy();
  }

  int dp(int v) {
    return Math.round(v * getResources().getDisplayMetrics().density);
  }

  static void drawBoard(Canvas canvas, int width, int height, int[] values) {
    Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
    float cw = width / 4f, ch = height / 4f;
    canvas.drawColor(Color.rgb(170, 160, 145));
    for (int i = 0; i < 16; i++) {
      float x = (i % 4) * cw, y = (i / 4) * ch;
      p.setColor(values[i] == 0 ? Color.rgb(200, 193, 181) : Color.rgb(238, 225, 198));
      canvas.drawRect(x + 5, y + 5, x + cw - 5, y + ch - 5, p);
      if (values[i] != 0) {
        p.setColor(Color.rgb(65, 60, 55));
        p.setTypeface(Typeface.create("sans-serif", Typeface.BOLD));
        p.setTextAlign(Paint.Align.CENTER);
        p.setTextSize(cw * (values[i] >= 10000 ? 0.23f : 0.32f));
        canvas.drawText(
            Integer.toString(values[i]),
            x + cw / 2,
            y + ch / 2 - (p.ascent() + p.descent()) / 2,
            p);
      }
    }
  }

  private void overlay(Canvas c, String title, String detail) {
    Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
    p.setColor(0xDDFFFFFF);
    c.drawRect(
        0, boardView.getHeight() * 0.35f, boardView.getWidth(), boardView.getHeight() * 0.70f, p);
    p.setColor(Color.DKGRAY);
    p.setTextAlign(Paint.Align.CENTER);
    p.setTypeface(Typeface.create("sans-serif", Typeface.BOLD));
    p.setTextSize(boardView.getWidth() * 0.11f);
    c.drawText(title, boardView.getWidth() / 2f, boardView.getHeight() * 0.49f, p);
    p.setTextSize(boardView.getWidth() * 0.07f);
    c.drawText(detail, boardView.getWidth() / 2f, boardView.getHeight() * 0.62f, p);
  }

  final class BoardView extends View {
    private float startX, startY;

    BoardView() {
      super(FixtureActivity.this);
    }

    @Override
    protected void onDraw(Canvas c) {
      drawBoard(c, getWidth(), getHeight(), values);
      if (winVisible) overlay(c, "You Win!", "Tap to continue");
      else if ((scenario.equals("terminal") || scenario.equals("final-four")) && isTerminal())
        overlay(c, "Game Over!", "");
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
      if (e.getAction() == MotionEvent.ACTION_DOWN) {
        startX = e.getX();
        startY = e.getY();
        return true;
      }
      if (e.getAction() == MotionEvent.ACTION_UP) {
        float dx = e.getX() - startX, dy = e.getY() - startY;
        if (winVisible) {
          if (Math.max(Math.abs(dx), Math.abs(dy)) > 30) blockedSwipes++;
          else {
            continueTaps++;
            if (SystemClock.uptimeMillis() - winShownAt >= 8000) {
              winVisible = false;
              winDismissed = true;
              winDismissedAt = SystemClock.uptimeMillis();
              invalidate();
            }
          }
          return true;
        }
        if (Math.max(Math.abs(dx), Math.abs(dy)) > 30)
          move(
              Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? "RIGHT" : "LEFT") : (dy > 0 ? "DOWN" : "UP"));
        return true;
      }
      return true;
    }
  }

  private boolean isTerminal() {
    for (int i = 0; i < 16; i++) {
      if (values[i] == 0) return false;
      if (i % 4 < 3 && values[i] == values[i + 1]) return false;
      if (i < 12 && values[i] == values[i + 4]) return false;
    }
    return true;
  }

  void move(String direction) {
    int wantedCell = -1, wantedTile = 4;
    JSONArray benchmarkPlans = null;
    try {
      // The stateful controller can now follow a merge route that differs
      // from the stateless advisor. Inject the spawn it actually requested.
      JSONObject status =
          new JSONObject(
              new String(
                  java.nio.file.Files.readAllBytes(
                      new java.io.File(getFilesDir(), "session-status.json").toPath()),
                  java.nio.charset.StandardCharsets.UTF_8));
      // The gesture-completed callback can update the status file before the
      // target receives ACTION_UP. Its move record has no presentation plans.
      // Use the committed decision from this same session and exact board.
      if (!status.has("plans")) {
        long activeSession = status.optLong("sessionId");
        String[] history =
            new String(
                    java.nio.file.Files.readAllBytes(
                        new java.io.File(getFilesDir(), "session-history.jsonl").toPath()),
                    java.nio.charset.StandardCharsets.UTF_8)
                .split("\n");
        for (int i = history.length - 1; i >= 0; i--) {
          JSONObject decision = new JSONObject(history[i]);
          if (!decision.optString("phase").equals("decision")
              || decision.optLong("sessionId") != activeSession
              || !direction.equals(decision.optString("action"))) continue;
          JSONArray tiles = decision.optJSONArray("tiles");
          boolean matches = tiles != null && tiles.length() == 16;
          for (int cell = 0; matches && cell < 16; cell++)
            matches = tiles.optInt(cell, -1) == values[cell];
          if (matches) {
            status = decision;
            break;
          }
        }
      }
      if (scenario.equals("speed")
          && benchmarkMoves > 100
          && status.optBoolean("running")
          && direction.equals(status.optString("action")))
        benchmarkPlans = status.optJSONArray("plans");
      JSONObject choice;
      if (status.optBoolean("running") && direction.equals(status.optString("action")))
        choice = status.getJSONObject("wanted");
      else
        choice =
            new JSONObject(
                    NativeSolver.solve(
                        new JSONObject()
                            .put("tiles", new JSONArray(values))
                            .put("depth", 3)
                            .put("beam_width", 128)
                            .toString()))
                .getJSONObject("wanted");
      wantedCell = choice.getInt("cell");
      wantedTile = choice.getInt("tile");
      if (status.optBoolean("running") && direction.equals(status.optString("action"))) {
        sawRepair |= status.optJSONObject("repair") != null;
        if ((scenario.startsWith("plans") || scenario.startsWith("roomy")) && moveCount == 0) {
          JSONArray options = status.getJSONArray("plans");
          int targetTile = scenario.equals("plans2") || scenario.equals("roomy2") ? 2 : 4;
          for (int i = 0; i < options.length(); i++) {
            JSONObject option = options.getJSONObject(i);
            if (option.getInt("tile") == 2) offeredTwos++;
            if (option.getInt("tile") == 4) offeredFours++;
            if (selectedPlan == null
                && option.getInt("tile") == targetTile
                && (option.getInt("cell") != wantedCell || option.getInt("tile") != wantedTile)) {
              selectedPlan = option;
            }
          }
          if (selectedPlan != null) {
            selectedAlternative = true;
            wantedCell = selectedPlan.getInt("cell");
            wantedTile = selectedPlan.getInt("tile");
          }
        }
      }
    } catch (Exception ignored) {
    }
    int[] next = values.clone();
    for (int line = 0; line < 4; line++) {
      int[] idx = new int[4], packed = new int[4], out = new int[4];
      int count = 0;
      for (int k = 0; k < 4; k++) {
        idx[k] =
            direction.equals("LEFT")
                ? line * 4 + k
                : direction.equals("RIGHT")
                    ? line * 4 + 3 - k
                    : direction.equals("UP") ? k * 4 + line : (3 - k) * 4 + line;
        if (values[idx[k]] > 0) packed[count++] = values[idx[k]];
      }
      int dst = 0;
      for (int src = 0; src < count; src++) {
        if (src + 1 < count && packed[src] == packed[src + 1]) {
          out[dst++] = packed[src] * 2;
          src++;
        } else out[dst++] = packed[src];
      }
      for (int k = 0; k < 4; k++) next[idx[k]] = out[k];
    }
    if (Arrays.equals(values, next)) return;
    before = values.clone();
    values = next;
    if (benchmarkPlans != null) {
      int preferredTile = moveCount % 10 == 9 ? 4 : 2;
      JSONObject selected = null;
      for (int i = 0; i < benchmarkPlans.length(); i++) {
        JSONObject option = benchmarkPlans.optJSONObject(i);
        if (option == null) continue;
        int cell = option.optInt("cell", -1), tile = option.optInt("tile");
        if (cell < 0 || cell >= 16 || values[cell] != 0 || (tile != 2 && tile != 4)) continue;
        if (selected == null) selected = option;
        if (tile == preferredTile) {
          selected = option;
          break;
        }
      }
      if (selected != null) {
        wantedCell = selected.optInt("cell");
        wantedTile = selected.optInt("tile");
        // Include deterministic rejected outcomes and real one-step Undo cycles.
        if (moveCount % 10 == 4) wantedTile = wantedTile == 2 ? 4 : 2;
      }
    }
    if (wantedCell < 0 || values[wantedCell] != 0) {
      for (int i = 0; i < 16; i++)
        if (values[i] == 0) {
          wantedCell = i;
          break;
        }
    }
    if (wantedCell >= 0)
      values[wantedCell] =
          scenario.equals("final-four")
              ? (undoCount < 2 ? 2 : 4)
              : scenario.equals("speed") && benchmarkMoves > 100
                  ? wantedTile
                  : (scenario.equals("step") && moveCount == 0)
                          || scenario.equals("speed")
                          || scenario.equals("repair")
                      ? 2
                      : wantedTile;
    actions.add(direction);
    actionTimes.add(SystemClock.elapsedRealtime());
    moveCount++;
    if (scenario.equals("win") && !winShown && Arrays.stream(values).max().orElse(0) >= 2048) {
      winShown = true;
      winVisible = true;
      winShownAt = SystemClock.uptimeMillis();
    }
    boardView.invalidate();
  }
}
