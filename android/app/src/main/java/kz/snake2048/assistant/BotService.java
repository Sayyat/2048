package kz.snake2048.assistant;

import android.accessibilityservice.*;
import android.app.*;
import android.content.*;
import android.graphics.*;
import android.os.*;
import android.view.*;
import android.view.accessibility.*;
import android.widget.*;
import java.lang.ref.WeakReference;
import java.util.*;
import java.util.concurrent.*;
import org.json.*;

public final class BotService extends AccessibilityService {
  private static WeakReference<BotService> instance = new WeakReference<>(null);

  public static BotService getInstance() {
    return instance.get();
  }

  private final Handler handler = new Handler(Looper.getMainLooper());
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private WindowManager windows;
  private LinearLayout panel, controlsPanel;
  private WindowManager.LayoutParams controlsParams;
  private boolean videoMode = false;
  private GridLayout inlineMilestones;
  private ScrollView milestoneScroll;
  private TextView milestonesHeader;
  private LinearLayout milestoneColumn, topControls, clockRow;
  private final List<TextView> milestoneLabels = new ArrayList<>();
  private final List<TextView> milestoneTimes = new ArrayList<>();
  private final List<Integer> milestoneTiles = new ArrayList<>();
  private int milestoneHighest = -1;
  private boolean upperAvailable = true, lowerAvailable = true;
  private TextView status;
  private PlanGrid planGrid;
  private TextView clockLabel;
  private Button playButton, speedButton, undoButton;
  private boolean gestureInFlight, attachProgress;
  private GameProgress progress = new GameProgress();
  private String progressTarget;
  private JSONObject strategyInfo;
  private int[] observedTiles;
  private final Runnable clockTick =
      new Runnable() {
        @Override
        public void run() {
          refreshClock();
          saveProgress();
          if (running) handler.postDelayed(this, 1000);
        }
      };
  private WindowManager.LayoutParams panelParams;
  private SharedPreferences prefs;
  private BoardReader reader;
  private Calibration calibration;
  private boolean running = false, reading = false;
  private boolean singleStep = false, stepDispatched = false;
  private int generation = 0;
  private View calibrator;
  private int[] lastRead;
  private int stable = 0, captures = 0;
  private int terminalReads = 0, lastMaximum = 0;
  private int[] lastTerminalSpawn;
  private final WinWait winWait = new WinWait();
  private int sessionMoves, sessionUndos, winTaps, ocrFailures;
  private boolean sawWin, winResumed;
  private long startedAt;
  private boolean awaitingObservation;
  private int rejectedFrames;
  private String lastAction = "";
  private int searchDepth, beamWidth;
  private long solveMs;
  private long screenshotMs, readMs, totalReadMs, screenshotRequests, screenshotIntervalErrors;
  private int frameRetries;
  private boolean fixtureVisualCache = true;
  private String fixtureCaptureSource = "auto", lastCaptureSource = "accessibility";
  private long minimumFrameNanos, totalScreenshotMs;
  // Android rate-limits accessibility screenshots. Remove idle time after
  // gestures, but space screenshot requests by at least 350 ms.
  private long lastScreenshotAt;
  private static final long SCREENSHOT_INTERVAL_MS = 350;
  private long sessionId;
  private JSONObject retryInfo;
  private JSONObject searchInfo;
  private JSONObject wantedInfo, escapeInfo, repairInfo;
  private JSONArray plansInfo;

  void useVisualCacheForFixture(boolean enabled) {
    if (target().equals(getPackageName())
        && (getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0)
      fixtureVisualCache = enabled;
  }

  void useCaptureForFixture(String source) {
    if (target().equals(getPackageName())
        && (getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0)
      fixtureCaptureSource = source == null ? "auto" : source;
  }

  void onScreenCaptureStopped() {
    if (lastCaptureSource.equals("projection") && (running || reading))
      pause("Screen stream stopped / enable screen capture to continue");
  }

  private boolean useProjection() {
    if (target().equals(getPackageName())) {
      if (fixtureCaptureSource.equals("accessibility")) return false;
      if (fixtureCaptureSource.equals("projection")) return true;
    }
    return ScreenCaptureService.getInstance() != null;
  }

  JSONObject performanceSnapshot() throws JSONException {
    return new JSONObject()
        .put("screenshots", screenshotRequests)
        .put("captureSource", lastCaptureSource)
        .put("totalCaptureMs", totalScreenshotMs)
        .put(
            "projectionFrames",
            ScreenCaptureService.getInstance() == null
                ? 0
                : ScreenCaptureService.getInstance().receivedFrames)
        .put(
            "lastFrameAgeMs",
            ScreenCaptureService.getInstance() == null
                ? 0
                : ScreenCaptureService.getInstance().lastFrameAgeMs)
        .put("lastScreenshotMs", screenshotMs)
        .put("lastReadMs", readMs)
        .put("totalReadMs", totalReadMs)
        .put("frames", reader == null ? 0 : reader.frames)
        .put("fastFrames", reader == null ? 0 : reader.fastFrames)
        .put("partialFrames", reader == null ? 0 : reader.partialFrames)
        .put("cachedCells", reader == null ? 0 : reader.cachedCells)
        .put("ocrFrames", reader == null ? 0 : reader.ocrFrames)
        .put("ocrCalls", reader == null ? 0 : reader.ocrCalls)
        .put("cacheBytes", reader == null ? 0 : reader.cacheBytes())
        .put("screenshotIntervalErrors", screenshotIntervalErrors)
        .put("frameRetries", frameRetries);
  }

  private void record(String phase) {
    try {
      JSONObject data =
          new JSONObject()
              .put("phase", phase)
              .put("running", running)
              .put("message", status == null ? "" : status.getText().toString())
              .put("moves", sessionMoves)
              .put("undos", sessionUndos)
              .put("maximum", lastMaximum)
              .put("winSeen", sawWin)
              .put("winResumed", winResumed)
              .put("continueTaps", winTaps)
              .put("elapsedMs", startedAt == 0 ? 0 : SystemClock.elapsedRealtime() - startedAt);
      data.put("performance", performanceSnapshot());
      data.put("action", lastAction)
          .put("searchDepth", searchDepth)
          .put("beamWidth", beamWidth)
          .put("solveMs", solveMs)
          .put("sessionId", sessionId)
          .put("timestampMs", System.currentTimeMillis());
      if (retryInfo != null) data.put("retry", retryInfo);
      if (searchInfo != null) data.put("search", searchInfo);
      if (wantedInfo != null) data.put("wanted", wantedInfo);
      if (repairInfo != null) data.put("repair", repairInfo);
      if (plansInfo != null) data.put("plans", plansInfo);
      if (escapeInfo != null) data.put("escape", escapeInfo);
      if (strategyInfo != null) data.put("strategyInfo", strategyInfo);
      data.put("gameElapsedMs", progress.elapsed(SystemClock.elapsedRealtime()))
          .put("speed", prefs.getInt("speed", 3));
      data.put("strategy", "apex");
      if (lastRead != null) {
        JSONArray tiles = new JSONArray();
        for (int tile : lastRead) tiles.put(tile);
        data.put("tiles", tiles);
      }
      android.util.AtomicFile file =
          new android.util.AtomicFile(new java.io.File(getFilesDir(), "session-status.json"));
      java.io.FileOutputStream out = file.startWrite();
      try {
        out.write(data.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));
        file.finishWrite(out);
      } catch (Exception e) {
        file.failWrite(out);
      }
      // Keep a bounded local history, including validated boards and the action
      // that followed them, so a later loss can be reconstructed.
      if (phase.equals("board")
          || phase.equals("decision")
          || phase.equals("paused")
          || phase.equals("win")
          || phase.equals("win_resumed")) {
        java.io.File journal = new java.io.File(getFilesDir(), "session-history.jsonl");
        if (journal.length() > 2_097_152) {
          java.io.File previous = new java.io.File(getFilesDir(), "session-history.previous.jsonl");
          if ((previous.exists() && !previous.delete()) || !journal.renameTo(previous))
            throw new java.io.IOException("Cannot rotate session journal");
        }
        try (java.io.FileOutputStream log = new java.io.FileOutputStream(journal, true)) {
          log.write((data + "\n").getBytes(java.nio.charset.StandardCharsets.UTF_8));
        }
      }
    } catch (Exception ignored) {
      /* Local diagnostics cannot stop the game. */
    }
  }

  @Override
  protected void onServiceConnected() {
    instance = new WeakReference<>(this);
    prefs = getSharedPreferences("bot", MODE_PRIVATE);
    reader = new BoardReader();
    windows = (WindowManager) getSystemService(WINDOW_SERVICE);
    calibration = Calibration.load(prefs);
    loadProgress();
    showPanel();
  }

  public void showPanel() {
    videoMode = false;
    if (panel != null) {
      applyVideoMode();
      dockPanels();
      setPanelsVisible(true);
      return;
    }
    planGrid = new PlanGrid(this);

    panel = new LinearLayout(this);
    panel.setOrientation(LinearLayout.HORIZONTAL);
    panel.setGravity(Gravity.CENTER_VERTICAL);
    panel.setPadding(dp(12), dp(8), dp(10), dp(8));
    panel.setBackground(UiTheme.rounded(this, UiTheme.PANEL_BG, UiTheme.BORDER, 14));
    panel.setOnClickListener(
        v -> {
          if (videoMode) setVideoMode(false);
          else showMilestones();
        });
    panel.setOnLongClickListener(
        v -> {
          if (videoMode) {
            setVideoMode(false);
            if (running) pause("Paused");
            return true;
          }
          return false;
        });

    LinearLayout details = new LinearLayout(this);
    details.setOrientation(LinearLayout.VERTICAL);
    details.setGravity(Gravity.CENTER_VERTICAL);
    panel.addView(details, new LinearLayout.LayoutParams(0, -1, 1));

    clockRow = new LinearLayout(this);
    clockRow.setOrientation(LinearLayout.HORIZONTAL);
    clockRow.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
    details.addView(clockRow, new LinearLayout.LayoutParams(-1, dp(42)));

    TextView clockIcon = smallLabel(20);
    clockIcon.setText("◷");
    clockIcon.setTextColor(UiTheme.MUTED);
    LinearLayout.LayoutParams iconLp = new LinearLayout.LayoutParams(-2, -2);
    iconLp.setMarginEnd(dp(6));
    clockRow.addView(clockIcon, iconLp);

    clockLabel = smallLabel(32);
    clockLabel.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
    clockLabel.setTextColor(UiTheme.INK);
    clockLabel.setMaxLines(1);
    clockLabel.setAutoSizeTextTypeUniformWithConfiguration(
        18, 32, 1, android.util.TypedValue.COMPLEX_UNIT_SP);
    clockLabel.setContentDescription("Game time / Milestones");
    clockRow.addView(clockLabel, new LinearLayout.LayoutParams(0, -1, 1));

    status = smallLabel(11);
    status.setTextColor(UiTheme.MUTED);
    status.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
    status.setMaxLines(1);
    status.setEllipsize(android.text.TextUtils.TruncateAt.END);
    setStatus("Calibrate · Read the board");
    LinearLayout.LayoutParams statusLp = new LinearLayout.LayoutParams(-1, -2);
    statusLp.topMargin = dp(2);
    details.addView(status, statusLp);

    topControls = new LinearLayout(this);
    topControls.setOrientation(LinearLayout.VERTICAL);
    topControls.setGravity(Gravity.CENTER_VERTICAL);
    LinearLayout.LayoutParams topControlsLayout = new LinearLayout.LayoutParams(dp(186), -1);
    topControlsLayout.setMarginStart(dp(8));
    panel.addView(topControls, topControlsLayout);

    LinearLayout playRow = controlRow(topControls);
    addButton(playRow, "▹|", "Step", () -> startBot(true));
    playButton =
        addButton(
            playRow,
            "▶",
            "Start",
            () -> {
              if (running) pause("Paused");
              else startBot();
            });
    speedButton =
        addButton(
            playRow,
            "",
            "Speed",
            () -> {
              prefs.edit().putInt("speed", (speed() + 1) % 4).apply();
              refreshControls();
            });
    undoButton =
        addButton(
            playRow,
            "∞",
            "Bot Undo",
            () -> {
              prefs.edit().putBoolean("reroll", !prefs.getBoolean("reroll", true)).apply();
              pause("Undo setting changed");
            });

    LinearLayout toolsRow = controlRow(topControls);
    addButton(toolsRow, "◎", "Calibrate", () -> calibrate());
    addButton(toolsRow, "▤", "Read board", () -> readOnly());
    addButton(toolsRow, "◉", "Video mode", () -> setVideoMode(true));

    controlsPanel = new LinearLayout(this);
    controlsPanel.setOrientation(LinearLayout.VERTICAL);
    controlsPanel.setGravity(Gravity.CENTER_VERTICAL);
    controlsPanel.setPadding(dp(8), dp(7), dp(8), dp(7));
    controlsPanel.setBackground(UiTheme.rounded(this, UiTheme.PANEL_BG, UiTheme.BORDER, 14));
    milestoneColumn = new LinearLayout(this);
    milestoneColumn.setOrientation(LinearLayout.VERTICAL);
    controlsPanel.addView(milestoneColumn, new LinearLayout.LayoutParams(-1, -1));
    milestonesHeader = smallLabel(11);
    milestonesHeader.setTypeface(Typeface.DEFAULT_BOLD);
    milestonesHeader.setText("MILESTONES");
    milestonesHeader.setGravity(Gravity.CENTER);
    milestonesHeader.setLetterSpacing(0.08f);
    milestonesHeader.setTextColor(UiTheme.TEAL_INK);
    milestonesHeader.setPadding(dp(4), 0, dp(4), dp(2));
    milestonesHeader.setOnClickListener(
        v -> {
          if (!videoMode) showMilestones();
        });
    milestoneColumn.addView(milestonesHeader, new LinearLayout.LayoutParams(-1, dp(18)));
    milestoneScroll = new ScrollView(this);
    milestoneScroll.setFillViewport(false);
    milestoneScroll.setVerticalScrollBarEnabled(false);
    inlineMilestones = new GridLayout(this);
    inlineMilestones.setColumnCount(2);
    milestoneScroll.addView(inlineMilestones, new ScrollView.LayoutParams(-1, -2));
    milestoneColumn.addView(milestoneScroll, new LinearLayout.LayoutParams(-1, 0, 1));

    panelParams = dockParams();
    controlsParams = dockParams();
    applyVideoMode();
    dockPanels();
    windows.addView(panel, panelParams);
    windows.addView(controlsPanel, controlsParams);
    setPanelsVisible(true);
    displayPlans(plansInfo);
    refreshClock();
    refreshControls();
  }

  private void setVideoMode(boolean enabled) {
    videoMode = enabled;
    applyVideoMode();
    dockPanels();
    refreshClock();
    refreshControls();
  }

  private void applyVideoMode() {
    if (topControls != null) topControls.setVisibility(videoMode ? View.GONE : View.VISIBLE);
    if (clockRow != null)
      clockRow.setGravity(
          Gravity.CENTER_VERTICAL | (videoMode ? Gravity.CENTER_HORIZONTAL : Gravity.START));
    if (clockLabel != null) {
      LinearLayout.LayoutParams lp = (LinearLayout.LayoutParams) clockLabel.getLayoutParams();
      lp.width = videoMode ? -2 : 0;
      lp.weight = videoMode ? 0f : 1f;
      clockLabel.setLayoutParams(lp);
      if (videoMode) {
        clockLabel.setAutoSizeTextTypeWithDefaults(TextView.AUTO_SIZE_TEXT_TYPE_NONE);
        clockLabel.setTextSize(34);
      } else {
        clockLabel.setAutoSizeTextTypeUniformWithConfiguration(
            18, 32, 1, android.util.TypedValue.COMPLEX_UNIT_SP);
      }
    }
    updateStatusVisibility();
  }

  private void updateStatusVisibility() {
    if (status == null) return;
    boolean show = !videoMode && !running && status.getText().length() > 0;
    status.setVisibility(show ? View.VISIBLE : View.GONE);
  }

  private LinearLayout controlRow(LinearLayout parent) {
    LinearLayout row = new LinearLayout(this);
    row.setOrientation(LinearLayout.HORIZONTAL);
    parent.addView(row, new LinearLayout.LayoutParams(-1, dp(48)));
    return row;
  }

  private void fitControlRows(LinearLayout parent, int height) {
    int rowHeight = Math.max(1, Math.min(dp(48), height / parent.getChildCount()));
    for (int i = 0; i < parent.getChildCount(); i++) {
      View row = parent.getChildAt(i);
      LinearLayout.LayoutParams lp = (LinearLayout.LayoutParams) row.getLayoutParams();
      lp.height = rowHeight;
      row.setLayoutParams(lp);
    }
  }

  private WindowManager.LayoutParams dockParams() {
    WindowManager.LayoutParams params =
        new WindowManager.LayoutParams(
            1,
            1,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT);
    params.gravity = Gravity.TOP | Gravity.LEFT;
    params.setFitInsetsTypes(0);
    return params;
  }

  private void setPanelsVisible(boolean visible) {
    if (panel != null) panel.setVisibility(visible && upperAvailable ? View.VISIBLE : View.GONE);
    if (controlsPanel != null)
      controlsPanel.setVisibility(visible && lowerAvailable ? View.VISIBLE : View.GONE);
  }

  private boolean placeDock(
      View view, WindowManager.LayoutParams params, OverlayLayout.Bounds bounds) {
    int height = Math.max(1, bounds.height);
    if (params.x == bounds.left
        && params.y == bounds.top
        && params.width == bounds.width
        && params.height == height) return false;
    params.x = bounds.left;
    params.y = bounds.top;
    params.width = bounds.width;
    params.height = height;
    if (view.isAttachedToWindow()) windows.updateViewLayout(view, params);
    return true;
  }

  private void dockPanels() {
    if (panelParams == null || controlsParams == null) return;
    int[] size = dimensions();
    calibration = Calibration.load(prefs);
    android.graphics.Insets insets =
        windows
            .getCurrentWindowMetrics()
            .getWindowInsets()
            .getInsetsIgnoringVisibility(
                WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
    Rect board = calibration.board;
    if (!calibration.valid(size[0], size[1])) {
      int side = Math.min(size[0] - dp(32), Math.max(dp(160), size[1] - dp(400)));
      board =
          new Rect(
              (size[0] - side) / 2,
              (size[1] - side) / 2,
              (size[0] + side) / 2,
              (size[1] + side) / 2);
    }
    OverlayLayout layout =
        OverlayLayout.place(
            size[0],
            size[1],
            insets.left,
            insets.top,
            insets.right,
            insets.bottom,
            board.left,
            board.top,
            board.right,
            board.bottom,
            calibration.undoX,
            calibration.undoY,
            getResources().getDisplayMetrics().density);
    upperAvailable = layout.upper.height > 0;
    lowerAvailable = layout.lower.height > 0;
    int desiredUpperHeight = Math.min(layout.upper.height, dp(videoMode ? 62 : 106));
    int upperTop = layout.upper.top + Math.max(0, (layout.upper.height - desiredUpperHeight) / 2);
    OverlayLayout.Bounds upperBounds =
        new OverlayLayout.Bounds(
            layout.upper.left, upperTop, layout.upper.width, desiredUpperHeight);
    if (placeDock(panel, panelParams, upperBounds)) {
      fitControlRows(topControls, desiredUpperHeight - dp(16));
    }
    placeDock(controlsPanel, controlsParams, layout.lower);
  }

  private void refreshMilestones() {
    if (inlineMilestones == null) return;
    int highest = Math.max(131072, progress.highestSeen);
    if (highest != milestoneHighest) {
      milestoneHighest = highest;
      inlineMilestones.removeAllViews();
      milestoneTiles.clear();
      milestoneLabels.clear();
      milestoneTimes.clear();
      for (long tile = 2048; tile <= highest; tile *= 2) milestoneTiles.add((int) tile);
      milestoneTiles.add(0);
      int rows = (milestoneTiles.size() + 1) / 2;
      for (int i = 0; i < milestoneTiles.size(); i++) {
        int tile = milestoneTiles.get(i);
        LinearLayout cell = new LinearLayout(this);
        cell.setOrientation(LinearLayout.HORIZONTAL);
        cell.setGravity(Gravity.CENTER_VERTICAL);
        cell.setPadding(dp(9), 0, dp(9), 0);
        cell.setBackground(UiTheme.rounded(this, UiTheme.CHIP_BG, UiTheme.BORDER_SUBTLE, 8));
        TextView label = smallLabel(14);
        label.setTypeface(Typeface.DEFAULT_BOLD);
        label.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        label.setMaxLines(1);
        label.setAutoSizeTextTypeUniformWithConfiguration(
            10, 14, 1, android.util.TypedValue.COMPLEX_UNIT_SP);
        label.setText(tile == 0 ? "Ideal" : Integer.toString(tile));
        label.setTextColor(tile == 0 ? UiTheme.TEAL_INK : UiTheme.MUTED);
        cell.addView(label, new LinearLayout.LayoutParams(0, -1, 1));
        milestoneLabels.add(label);
        TextView time = smallLabel(15);
        time.setTypeface(Typeface.MONOSPACE);
        time.setGravity(Gravity.CENTER_VERTICAL | Gravity.END);
        time.setMaxLines(1);
        time.setAutoSizeTextTypeUniformWithConfiguration(
            10, 15, 1, android.util.TypedValue.COMPLEX_UNIT_SP);
        cell.addView(time, new LinearLayout.LayoutParams(dp(72), -1));
        milestoneTimes.add(time);
        cell.setOnClickListener(
            v -> {
              if (!videoMode) showMilestones();
            });
        int col = i / rows;
        GridLayout.LayoutParams lp =
            new GridLayout.LayoutParams(GridLayout.spec(i % rows), GridLayout.spec(col, 1f));
        lp.width = 0;
        lp.height = dp(33);
        lp.setMargins(col == 0 ? 0 : dp(4), dp(2), col == 0 ? dp(4) : 0, dp(2));
        inlineMilestones.addView(cell, lp);
      }
    }
    for (int i = 0; i < milestoneTiles.size(); i++) {
      int tile = milestoneTiles.get(i);
      Long reached = tile == 0 ? progress.snakeFinishedMs : progress.milestones.get(tile);
      TextView timeView = milestoneTimes.get(i);
      timeView.setText(GameProgress.display(reached));
      timeView.setTextColor(reached == null ? UiTheme.FAINT : UiTheme.INK);
      timeView.setTypeface(Typeface.MONOSPACE, reached == null ? Typeface.NORMAL : Typeface.BOLD);
    }
  }

  private TextView smallLabel(int size) {
    TextView label = new TextView(this);
    label.setTextSize(size);
    label.setTextColor(UiTheme.INK);
    label.setGravity(Gravity.CENTER_VERTICAL);
    return label;
  }

  private int speed() {
    return Math.max(0, Math.min(3, prefs.getInt("speed", 3)));
  }

  private void refreshControls() {
    if (playButton != null) {
      playButton.setText(running ? "Ⅱ" : "▶");
      UiTheme.styleFlatButton(
          playButton,
          running ? UiTheme.RED_BG : UiTheme.GREEN_BG,
          running ? UiTheme.RED_BORDER : UiTheme.GREEN_BORDER,
          running ? UiTheme.RED_INK : UiTheme.GREEN_INK,
          10);
      playButton.setContentDescription(running ? "Pause" : "Start");
      playButton.setTooltipText(running ? "Pause" : "Start");
    }
    if (speedButton != null) {
      speedButton.setText(new String[] {"›", "››", "›››", "››››"}[speed()]);
      String name = new String[] {"Slow", "Normal", "Fast", "Turbo"}[speed()];
      speedButton.setContentDescription("Speed: " + name);
      speedButton.setTooltipText(name);
    }
    if (undoButton != null) {
      boolean enabled = prefs.getBoolean("reroll", true);
      UiTheme.styleFlatButton(
          undoButton,
          enabled ? UiTheme.TEAL_BG : UiTheme.OFF_BG,
          enabled ? UiTheme.TEAL_BORDER : UiTheme.OFF_BORDER,
          enabled ? UiTheme.TEAL_INK : UiTheme.FAINT,
          10);
      undoButton.setContentDescription("Bot Undo " + (enabled ? "ON" : "OFF"));
      undoButton.setTooltipText(undoButton.getContentDescription());
    }
    updateStatusVisibility();
  }

  private void refreshClock() {
    if (clockLabel != null)
      clockLabel.setText(GameProgress.display(progress.elapsed(SystemClock.elapsedRealtime())));
    refreshMilestones();
  }

  private void loadProgress() {
    String selected = target();
    if (selected.equals(progressTarget)) return;
    progress = new GameProgress();
    progressTarget = selected;
    try {
      JSONObject saved =
          new JSONObject(getSharedPreferences("progress", MODE_PRIVATE).getString(selected, "{}"));
      JSONArray board = saved.optJSONArray("board");
      if (saved.optInt("version") != 1 || board == null || board.length() != 16) return;
      int[] tiles = new int[16];
      for (int i = 0; i < 16; i++) {
        int value = board.getInt(i);
        if (value < 0 || (value != 0 && (value < 2 || (value & (value - 1)) != 0))) return;
        tiles[i] = value;
      }
      progress.reset(tiles);
      progress.accumulatedMs = Math.max(0, saved.optLong("elapsedMs"));
      progress.highestSeen = Math.max(progress.highestSeen, saved.optInt("highestSeen"));
      JSONArray times = saved.optJSONArray("milestones");
      if (times != null)
        for (int i = 0; i < times.length(); i++) {
          JSONArray pair = times.optJSONArray(i);
          if (pair == null) continue;
          int tile = pair.optInt(0);
          long time = pair.optLong(1, -1);
          if (tile >= 2048
              && tile <= progress.highestSeen
              && (tile & (tile - 1)) == 0
              && time >= 0
              && time <= progress.accumulatedMs) progress.milestones.put(tile, time);
        }
      long finished = saved.optLong("snakeFinishedMs", -1);
      if (finished >= 0 && finished <= progress.accumulatedMs) progress.snakeFinishedMs = finished;
      progress.snakeSeen |= saved.optBoolean("snakeSeen") || progress.snakeFinishedMs != null;
    } catch (JSONException ignored) {
      progress = new GameProgress();
    }
  }

  private void saveProgress() {
    if (prefs == null || progressTarget == null || progress.lastBoard == null) return;
    try {
      JSONArray board = new JSONArray(), times = new JSONArray();
      for (int tile : progress.lastBoard) board.put(tile);
      for (Map.Entry<Integer, Long> entry : progress.milestones.entrySet())
        times.put(new JSONArray().put(entry.getKey()).put(entry.getValue()));
      JSONObject saved =
          new JSONObject()
              .put("version", 1)
              .put("board", board)
              .put("elapsedMs", progress.elapsed(SystemClock.elapsedRealtime()))
              .put("highestSeen", progress.highestSeen)
              .put("milestones", times)
              .put("snakeSeen", progress.snakeSeen)
              .put("snakeFinishedMs", progress.snakeFinishedMs);
      getSharedPreferences("progress", MODE_PRIVATE)
          .edit()
          .putString(progressTarget, saved.toString())
          .apply();
    } catch (JSONException ignored) {
    }
  }

  private void showMilestones() {
    pause("Paused / Milestones");
    TextView text = smallLabel(16);
    text.setTypeface(Typeface.MONOSPACE);
    text.setPadding(dp(16), dp(16), dp(16), dp(16));
    text.setText(progress.milestoneText());
    ScrollView scroll = new ScrollView(this);
    scroll.addView(text);
    AlertDialog dialog =
        new AlertDialog.Builder(this)
            .setTitle("Milestones")
            .setView(scroll)
            .setPositiveButton("Close", null)
            .setNeutralButton(
                "Reset time",
                (d, w) -> {
                  progress.reset(progress.lastBoard);
                  saveProgress();
                  refreshClock();
                  record("clock_reset");
                })
            .create();
    dialog.getWindow().setType(WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY);
    dialog.show();
  }

  private void clearTarget() {
    if (planGrid != null) planGrid.showTarget(-1, plansInfo);
  }

  private void clearStrategy() {
    clearTarget();
    strategyInfo = null;
    displayPlans(null);
  }

  private void showStrategy() {
    clearTarget();
    int cell = StrategyView.target(strategyInfo, observedTiles);
    if (planGrid != null) planGrid.showTarget(cell, plansInfo);
  }

  private int dp(int value) {
    return Math.round(value * getResources().getDisplayMetrics().density);
  }

  private void setStatus(CharSequence text) {
    if (status != null) {
      status.setText(text == null ? "" : text.toString().replace(" / ", " · "));
      updateStatusVisibility();
    }
  }

  void displayPlans(JSONArray plans) {
    plansInfo = plans;
    if (planGrid != null) planGrid.showPlans(plans);
  }

  String[] planLabels() {
    return planGrid == null ? new String[0] : planGrid.labels();
  }

  private Button addButton(LinearLayout parent, String text, String description, Runnable action) {
    Button b = new Button(this);
    b.setText(text);
    b.setTextSize(16);
    b.setTypeface(Typeface.DEFAULT_BOLD);
    b.setContentDescription(description);
    b.setTooltipText(description);
    b.setOnLongClickListener(
        v -> {
          Toast.makeText(this, b.getContentDescription(), Toast.LENGTH_SHORT).show();
          return true;
        });
    b.setMinWidth(0);
    b.setMinHeight(0);
    b.setPadding(0, 0, 0, 0);
    UiTheme.styleFlatButton(b, UiTheme.CHIP_BG, UiTheme.BORDER, UiTheme.INK, 10);
    LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, -1, 1);
    lp.setMargins(dp(2), dp(2), dp(2), dp(2));
    parent.addView(b, lp);
    b.setOnClickListener(v -> action.run());
    return b;
  }

  public void pause(String message) {
    android.util.Log.i("Snake2048", message);
    boolean moving = gestureInFlight || awaitingObservation;
    running = false;
    reading = false;
    awaitingObservation = false;
    rejectedFrames = 0;
    winWait.reset();
    generation++;
    ScreenCaptureService capture = ScreenCaptureService.getInstance();
    if (capture != null) capture.cancelPending();
    handler.removeCallbacksAndMessages(null);
    progress.stop(SystemClock.elapsedRealtime());
    saveProgress();
    if (moving) clearStrategy();
    refreshClock();
    refreshControls();
    if (status != null) setStatus(message);
    record("paused");
  }

  private String target() {
    return prefs.getString("target", "com.androbaby.original2048");
  }

  private boolean targetVisible() {
    AccessibilityNodeInfo root = getRootInActiveWindow();
    return root != null
        && target().contentEquals(root.getPackageName() == null ? "" : root.getPackageName());
  }

  private int[] dimensions() {
    android.util.DisplayMetrics dm = new android.util.DisplayMetrics();
    windows.getDefaultDisplay().getRealMetrics(dm);
    return new int[] {dm.widthPixels, dm.heightPixels};
  }

  private boolean ready() {
    if (!targetVisible()) {
      pause("Open the selected 2048 game first");
      return false;
    }
    boolean localFixture =
        target().equals(getPackageName())
            && (getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE)
                != 0;
    if (!localFixture
        && ((android.net.ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE))
                .getActiveNetwork()
            != null) {
      pause("Offline mode: turn off Wi-Fi and mobile data");
      return false;
    }
    if (!((PowerManager) getSystemService(POWER_SERVICE)).isInteractive()
        || ((KeyguardManager) getSystemService(KEYGUARD_SERVICE)).isKeyguardLocked()) {
      pause("Screen locked");
      return false;
    }
    int[] d = dimensions();
    calibration = Calibration.load(prefs);
    if (!calibration.valid(d[0], d[1])) {
      pause("Calibrate the board first");
      return false;
    }
    dockPanels();
    View[] docks = {panel, controlsPanel};
    WindowManager.LayoutParams[] positions = {panelParams, controlsParams};
    for (int i = 0; i < docks.length; i++) {
      View dock = docks[i];
      if (dock.getVisibility() != View.VISIBLE) continue;
      // Both docks use absolute screen coordinates. A view can still report
      // its previous frame immediately after a new calibration is applied.
      WindowManager.LayoutParams position = positions[i];
      Rect bounds =
          new Rect(
              position.x, position.y, position.x + position.width, position.y + position.height);
      if (Rect.intersects(bounds, calibration.board)
          || (calibration.undoX >= 0 && bounds.contains(calibration.undoX, calibration.undoY))) {
        pause("Panel overlaps the game / Calibrate again");
        return false;
      }
    }
    return true;
  }

  void startBot() {
    startBot(false);
  }

  void startStep() {
    startBot(true);
  }

  boolean isRunning() {
    return running;
  }

  private void startBot(boolean oneStep) {
    pause("Starting");
    reader.clearVisualCache();
    screenshotMs = readMs = totalReadMs = screenshotRequests = screenshotIntervalErrors = 0;
    frameRetries = 0;
    totalScreenshotMs = 0;
    minimumFrameNanos = System.nanoTime();
    singleStep = oneStep;
    stepDispatched = false;
    terminalReads = 0;
    lastTerminalSpawn = null;
    reader.expectTerminalCell(-1);
    sessionMoves = sessionUndos = winTaps = ocrFailures = 0;
    sawWin = winResumed = false;
    startedAt = SystemClock.elapsedRealtime();
    sessionId = System.currentTimeMillis();
    retryInfo = null;
    searchInfo = null;
    wantedInfo = escapeInfo = repairInfo = null;
    displayPlans(null);

    lastAction = "";
    searchDepth = beamWidth = 0;
    solveMs = 0;
    awaitingObservation = false;
    rejectedFrames = 0;
    loadProgress();
    attachProgress = true;
    clearStrategy();
    if (!ready()) return;
    if (!prefs.getBoolean("verified", false)) {
      pause("Read and confirm the 16 tiles first");
      return;
    }
    final int token = generation;
    setStatus("Starting Rust solver...");
    worker.execute(
        () -> {
          try {
            NativeSolver.session("reset");
            handler.post(
                () -> {
                  if (token != generation) return;
                  running = true;
                  gestureInFlight = false;
                  progress.start(SystemClock.elapsedRealtime());
                  refreshControls();
                  handler.post(clockTick);
                  record("started");
                  lastRead = null;
                  stable = 0;
                  captures = 0;
                  capture(token);
                });
          } catch (Throwable e) {
            handler.post(
                () -> {
                  if (token == generation) pause("Rust solver unavailable: " + e.getMessage());
                });
          }
        });
  }

  private void readOnly() {
    pause("Reading");
    reader.clearVisualCache();
    clearStrategy();
    if (!ready()) return;
    reading = true;
    minimumFrameNanos = System.nanoTime();
    ocrFailures = 0;
    lastRead = null;
    stable = 0;
    captures = 0;
    capture(generation);
  }

  private void capture(int token) {
    if (token != generation || (!running && !reading)) return;
    if (!ready()) return;
    long now = SystemClock.elapsedRealtime();
    boolean stream = useProjection();
    long cooldown = stream ? 0 : SCREENSHOT_INTERVAL_MS - (now - lastScreenshotAt);
    if (cooldown > 0) {
      handler.postDelayed(() -> capture(token), cooldown);
      return;
    }
    if (winWait.timedOut(SystemClock.elapsedRealtime())) {
      pause("Win screen stayed open for 60s / tap Continue manually");
      return;
    }
    if (++captures > 12 && !winWait.active()) {
      pause("Board did not stabilize; try Read again");
      return;
    }
    screenshotRequests++;
    final long screenshotStarted = now;
    lastCaptureSource = stream ? "projection" : "accessibility";
    if (stream) {
      ScreenCaptureService capture = ScreenCaptureService.getInstance();
      if (capture == null) {
        pause("Enable screen capture first");
        return;
      }
      capture.request(
          calibration.board,
          minimumFrameNanos,
          (screen, error) -> {
            if (token != generation) {
              if (screen != null) screen.recycle();
              return;
            }
            if (error != null) {
              pause(error);
              return;
            }
            Calibration cropped =
                new Calibration(
                    new Rect(0, 0, screen.getWidth(), screen.getHeight()),
                    -1,
                    -1,
                    screen.getWidth(),
                    screen.getHeight());
            readCapturedScreen(token, screen, screenshotStarted, cropped);
          });
      return;
    }
    lastScreenshotAt = now;
    takeScreenshot(
        Display.DEFAULT_DISPLAY,
        getMainExecutor(),
        new TakeScreenshotCallback() {
          public void onSuccess(ScreenshotResult result) {
            Bitmap screen = null;
            try {
              Bitmap hardware =
                  Bitmap.wrapHardwareBuffer(result.getHardwareBuffer(), result.getColorSpace());
              if (hardware != null) {
                screen = hardware.copy(Bitmap.Config.ARGB_8888, false);
                hardware.recycle();
              }
            } finally {
              result.getHardwareBuffer().close();
            }
            readCapturedScreen(token, screen, screenshotStarted);
          }

          public void onFailure(int error) {
            if (token != generation) return;
            if (error == ERROR_TAKE_SCREENSHOT_INTERVAL_TIME_SHORT) {
              screenshotIntervalErrors++;
              handler.postDelayed(() -> capture(token), SCREENSHOT_INTERVAL_MS);
            } else pause("Screenshot error " + error + "; check Accessibility");
          }
        });
  }

  private void readCapturedScreen(int token, Bitmap screen, long screenshotStarted) {
    readCapturedScreen(token, screen, screenshotStarted, calibration);
  }

  private void readCapturedScreen(
      int token, Bitmap screen, long screenshotStarted, Calibration frameCalibration) {
    if (screen == null) {
      if (token == generation) pause("Cannot read screenshot");
      return;
    }
    if (token != generation) {
      screen.recycle();
      return;
    }
    screenshotMs = SystemClock.elapsedRealtime() - screenshotStarted;
    totalScreenshotMs += screenshotMs;
    final long readStarted = SystemClock.elapsedRealtime();
    reader.read(
        screen,
        frameCalibration,
        running && speed() == 3 && (fixtureVisualCache || !target().equals(getPackageName())),
        (tiles, error) -> {
          if (token != generation) return;
          readMs = SystemClock.elapsedRealtime() - readStarted;
          totalReadMs += readMs;
          if (error != null) {
            if (error.equals("WIN")) {
              onWin(token);
              return;
            }
            if (error.equals("GAME_OVER")) {
              onTerminal(token);
              return;
            }
            if (winWait.active()) {
              setStatus("Win transition / waiting for readable board...");
              handler.postDelayed(() -> capture(token), 800);
              return;
            }
            if (++ocrFailures < 3) {
              lastRead = null;
              stable = 0;
              setStatus("Uncertain screen / retrying OCR...");
              record("ocr_retry");
              handler.postDelayed(() -> capture(token), 400);
              return;
            }
            pause(error);
            return;
          }
          onBoard(token, tiles);
        });
  }

  private void onBoard(int token, int[] board) {
    ocrFailures = 0;
    terminalReads = 0;
    lastMaximum = Arrays.stream(board).max().orElse(0);
    stable = Arrays.equals(lastRead, board) ? stable + 1 : 1;
    lastRead = board.clone();
    boolean waitedForWin = winWait.active();
    if (!winWait.allowBoard(SystemClock.elapsedRealtime(), stable >= 2)) {
      setStatus("Win screen closed / waiting for stable board...");
      handler.postDelayed(() -> capture(token), 700);
      return;
    }
    if (waitedForWin) {
      winResumed = true;
      record("win_resumed");
    }
    if (stable < 2 && !awaitingObservation) {
      setStatus("Verifying stable screen...");
      handler.postDelayed(() -> capture(token), 100);
      return;
    }
    if (reading) {
      reading = false;
      preview(board);
      return;
    }
    if (!running) return;
    record("board");
    setStatus("Thinking / max " + Arrays.stream(board).max().orElse(0));
    JSONObject request = new JSONObject();
    try {
      JSONArray tiles = new JSONArray();
      for (int v : board) tiles.put(v);
      request
          .put("tiles", tiles)
          .put("can_undo", calibration.undoX >= 0)
          .put("allow_reroll", prefs.getBoolean("reroll", true));
    } catch (JSONException e) {
      pause(e.getMessage());
      return;
    }
    solve(token, request);
  }

  private void onTerminal(int token) {
    if (!running) {
      pause("Game Over / use Undo to restore the board");
      return;
    }
    int[] terminalSpawn = reader.terminalSpawn();
    if (!Arrays.equals(lastTerminalSpawn, terminalSpawn)) terminalReads = 0;
    lastTerminalSpawn = terminalSpawn;
    if (++terminalReads < 2) {
      setStatus("Verifying Game Over...");
      // The capture backend already enforces fresh/stable projection frames
      // or the Accessibility screenshot interval. Verify again without idle time.
      handler.post(() -> capture(token));
      return;
    }
    try {
      JSONObject request =
          new JSONObject()
              .put("terminal", true)
              .put("can_undo", calibration.undoX >= 0)
              .put("allow_reroll", prefs.getBoolean("reroll", true));
      if (terminalSpawn != null)
        request.put(
            "terminal_spawn",
            new JSONObject().put("cell", terminalSpawn[0]).put("tile", terminalSpawn[1]));
      solve(token, request);
    } catch (JSONException e) {
      pause(e.getMessage());
    }
  }

  private void onWin(int token) {
    if (!running) {
      pause("Win screen / Start to continue automatically");
      return;
    }
    lastRead = null;
    stable = 0;
    terminalReads = 0;
    captures = 0;
    sawWin = true;
    record("win");
    WinWait.Action action = winWait.observeWin(SystemClock.elapsedRealtime());
    if (action == WinWait.Action.TIMEOUT) {
      pause("Win screen stayed open for 60s / tap Continue manually");
      return;
    }
    setStatus("2048 reached / waiting for Tap to continue...");
    if (action == WinWait.Action.WAIT) {
      handler.postDelayed(() -> capture(token), 800);
      return;
    }
    if (!ready()) return;
    Path path = new Path();
    android.graphics.PointF target = reader.continueTarget(calibration.board);
    // Androbaby's win hit test uses X for both board bounds. On portrait
    // screens its visual Continue label center can therefore ignore every tap.
    if ("com.androbaby.original2048"
        .equals(prefs.getString("target", "com.androbaby.original2048")))
      target.x = calibration.board.left + calibration.board.width() * 0.9f;
    path.moveTo(target.x, target.y);
    GestureDescription tap =
        new GestureDescription.Builder()
            .addStroke(new GestureDescription.StrokeDescription(path, 0, 80))
            .build();
    if (!dispatchGesture(
        tap,
        new GestureResultCallback() {
          @Override
          public void onCompleted(GestureDescription g) {
            if (token == generation) {
              minimumFrameNanos = System.nanoTime();
              winTaps++;
              record("continue");
              handler.postDelayed(() -> capture(token), 800);
            }
          }

          @Override
          public void onCancelled(GestureDescription g) {
            if (token == generation) pause("Continue tap cancelled");
          }
        },
        null)) pause("Continue tap rejected");
  }

  private void solve(int token, JSONObject request) {
    final long observedAt = SystemClock.elapsedRealtime();
    worker.execute(
        () -> {
          try {
            long solveStarted = SystemClock.elapsedRealtime();
            JSONObject reply = new JSONObject(NativeSolver.session(request.toString()));
            long duration = SystemClock.elapsedRealtime() - solveStarted;
            handler.post(
                () -> {
                  if (token != generation || !running) return;
                  if (reply.has("error")) {
                    if (reply.optBoolean("retryable", false) && ++rejectedFrames < 3) {
                      frameRetries++;
                      reader.requireFullOcr();
                      setStatus("Waiting for completed move...");
                      record("frame_retry");
                      handler.postDelayed(() -> capture(token), 100);
                      return;
                    }
                    pause(reply.optString("error"));
                    return;
                  }
                  awaitingObservation = false;
                  gestureInFlight = false;
                  rejectedFrames = 0;

                  String action = reply.optString("action", "STOP");
                  reader.expectTerminalCell(reply.optInt("terminal_finish_cell", -1));
                  lastAction = action;
                  retryInfo = reply.optJSONObject("retry");
                  wantedInfo = reply.optJSONObject("wanted");
                  repairInfo = reply.optJSONObject("repair");
                  displayPlans(reply.optJSONArray("plans"));
                  strategyInfo = reply.optJSONObject("strategy_info");
                  JSONArray verified = reply.optJSONArray("observed_tiles");
                  observedTiles = null;
                  if (verified != null && verified.length() == 16) {
                    observedTiles = new int[16];
                    for (int i = 0; i < 16; i++) observedTiles[i] = verified.optInt(i);
                    reader.acceptVerifiedBoard(observedTiles);
                    if (attachProgress) {
                      progress.attach(observedTiles, observedAt);
                      attachProgress = false;
                    } else progress.observe(observedTiles, observedAt);
                  }
                  showStrategy();
                  if (action.equals("STOP")
                      || (singleStep && stepDispatched && reply.optBoolean("accepted_turn", false)))
                    progress.stop(observedAt);
                  saveProgress();
                  refreshClock();
                  escapeInfo = reply.optJSONObject("escape");
                  solveMs = duration;
                  JSONObject search = reply.optJSONObject("search");
                  searchInfo = search;
                  if (search != null) {
                    searchDepth = search.optInt("depth");
                    beamWidth = search.optInt("beam_width");
                  }
                  record("decision");
                  if (action.equals("STOP")) {
                    String reason = reply.optString("stop_reason");
                    if (reason.equals("no_one_undo_escape"))
                      pause(
                          "No rescue / "
                              + (escapeInfo == null ? 0 : escapeInfo.optInt("outcomes"))
                              + " outcomes checked");
                    else if (reason.equals("retry_limit"))
                      pause("Retry limit reached; impossibility not proven");
                    else if (reason.equals("undo_disabled")) pause("Enable Bot undo for Apex");
                    else if (reason.equals("undo_position_unknown"))
                      pause("Game Over / no known bot Undo position");
                    else if (reason.equals("target_reached")) pause("Complete / full snake");
                    else pause("Apex stopped / " + reason);
                    return;
                  }
                  if (singleStep && stepDispatched && reply.optBoolean("accepted_turn", false)) {
                    pause("Step verified / Apex turn complete");
                    return;
                  }
                  if (!ready()) return;
                  setStatus(action.equals("UNDO") ? "Restoring move" : "Playing");
                  handler.postDelayed(
                      () -> {
                        if (token == generation && running && ready()) gesture(token, action);
                      },
                      ActionTiming.delayMillis(
                          singleStep, request.optBoolean("terminal"), action, speed()));
                });
          } catch (Throwable e) {
            handler.post(
                () -> {
                  if (token == generation) pause("Solver error: " + e.getMessage());
                });
          }
        });
  }

  private void gesture(int token, String action) {
    if (token != generation || !running) return;
    clearStrategy();
    gestureInFlight = true;
    Rect b = calibration.board;
    float x = b.exactCenterX(), y = b.exactCenterY(), ex = x, ey = y;
    boolean undo = action.equals("UNDO");
    if (undo) {
      if (calibration.undoX < 0) {
        pause("Undo not calibrated");
        return;
      }
      x = ex = calibration.undoX;
      y = ey = calibration.undoY;
    } else
      switch (action) {
        case "UP":
          ey -= b.height() * 0.34f;
          break;
        case "DOWN":
          ey += b.height() * 0.34f;
          break;
        case "LEFT":
          ex -= b.width() * 0.34f;
          break;
        case "RIGHT":
          ex += b.width() * 0.34f;
          break;
        default:
          pause("Unknown action");
          return;
      }
    Path path = new Path();
    path.moveTo(x, y);
    if (!undo) path.lineTo(ex, ey);
    GestureDescription gesture =
        new GestureDescription.Builder()
            .addStroke(new GestureDescription.StrokeDescription(path, 0, undo ? 45 : 90))
            .build();
    boolean sent =
        dispatchGesture(
            gesture,
            new GestureResultCallback() {
              @Override
              public void onCompleted(GestureDescription g) {
                if (token != generation) return;
                minimumFrameNanos = System.nanoTime();
                awaitingObservation = true;
                if (undo) sessionUndos++;
                else sessionMoves++;
                record(undo ? "undo" : "move");
                stepDispatched = true;
                terminalReads = 0;
                lastRead = null;
                stable = 0;
                captures = 0;
                handler.postDelayed(() -> capture(token), useProjection() ? 0 : 80);
              }

              @Override
              public void onCancelled(GestureDescription g) {
                if (token == generation) pause("Gesture cancelled");
              }
            },
            null);
    if (!sent) pause("Gesture rejected by Android");
  }

  private void preview(int[] tiles) {
    StringBuilder text = new StringBuilder();
    for (int row = 0; row < 4; row++) {
      for (int col = 0; col < 4; col++)
        text.append(
            String.format(
                java.util.Locale.ROOT,
                "%7s",
                tiles[row * 4 + col] == 0 ? "." : Integer.toString(tiles[row * 4 + col])));
      text.append('\n');
    }
    text.append("\nБарлық 16 ұяшық экрандағы тақтамен бірдей ме? Сәйкес болса ғана растаңыз.");
    TextView content = new TextView(this);
    content.setTypeface(Typeface.MONOSPACE);
    content.setTextSize(14);
    content.setPadding(20, 20, 20, 20);
    content.setText(text);
    AlertDialog dialog =
        new AlertDialog.Builder(this)
            .setTitle("Read / тексеру")
            .setView(content)
            .setPositiveButton(
                "Сәйкес / Confirm",
                (d, w) -> {
                  prefs.edit().putBoolean("verified", true).apply();
                  if (GameProgress.freshBoard(tiles)) {
                    progress.reset(tiles);
                    saveProgress();
                    refreshClock();
                  }
                  setStatus("Verified. Start when ready.");
                })
            .setNegativeButton(
                "Қате / Recalibrate",
                (d, w) -> {
                  prefs.edit().putBoolean("verified", false).apply();
                  setStatus("Recalibrate and Read again");
                })
            .create();
    dialog.getWindow().setType(WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY);
    dialog.show();
  }

  void calibrate() {
    pause("Calibrating");
    reader.clearVisualCache();
    clearStrategy();
    if (!targetVisible()) {
      pause("Open the game first");
      return;
    }
    prefs.edit().putBoolean("verified", false).apply();
    setPanelsVisible(false);
    int[] size = dimensions();
    calibrator = new CalibrationOverlay(this, size[0], size[1], this::finishCalibration);
    WindowManager.LayoutParams params =
        new WindowManager.LayoutParams(
            -1,
            -1,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT);
    params.gravity = Gravity.TOP | Gravity.LEFT;
    params.setFitInsetsTypes(0);
    windows.addView(calibrator, params);
  }

  private void finishCalibration(Calibration value) {
    if (calibrator != null) {
      windows.removeView(calibrator);
      calibrator = null;
    }
    if (value != null) {
      calibration = value;
      value.save(prefs);
    }
    dockPanels();
    setPanelsVisible(true);
    setStatus(value == null ? "Calibration cancelled" : "Calibrated. Read the board next.");
  }

  @Override
  public void onAccessibilityEvent(AccessibilityEvent event) {
    if (panel == null || prefs == null) return;
    if (targetVisible()) {
      if (!running && !reading && !target().equals(progressTarget)) {
        loadProgress();
        clearStrategy();
        refreshClock();
      }
      if (calibrator == null) {
        dockPanels();
        setPanelsVisible(true);
      }
    } else {
      if (running || reading) pause("Game left foreground");
      if (calibrator != null) finishCalibration(null);
      setPanelsVisible(false);
      clearTarget();
    }
  }

  @Override
  public void onInterrupt() {
    pause("Accessibility interrupted");
  }

  @Override
  public void onDestroy() {
    pause("Service stopped");
    if (panel != null) windows.removeView(panel);
    if (controlsPanel != null) windows.removeView(controlsPanel);
    if (calibrator != null) windows.removeView(calibrator);
    if (reader != null) reader.close();
    worker.shutdownNow();
    instance.clear();
    super.onDestroy();
  }
}
