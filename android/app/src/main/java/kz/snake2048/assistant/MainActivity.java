package kz.snake2048.assistant;

import android.app.*;
import android.content.*;
import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Bundle;
import android.provider.Settings;
import android.view.*;
import android.widget.*;

public final class MainActivity extends Activity {
  private SharedPreferences prefs;
  private TextView serviceDot, serviceState, streamDot, streamState;
  private Button capture;
  private static final int CAPTURE_REQUEST = 2048;
  private final android.os.Handler ui = new android.os.Handler(android.os.Looper.getMainLooper());
  private final Runnable refresh =
      new Runnable() {
        @Override
        public void run() {
          boolean serviceOn = BotService.getInstance() != null;
          boolean streaming = ScreenCaptureService.getInstance() != null;
          serviceDot.setTextColor(serviceOn ? UiTheme.GREEN_INK : UiTheme.FAINT);
          serviceState.setText(serviceOn ? "Қосулы" : "Өшірулі");
          serviceState.setTextColor(serviceOn ? UiTheme.GREEN_INK : UiTheme.MUTED);

          streamDot.setTextColor(streaming ? UiTheme.TEAL_INK : UiTheme.FAINT);
          streamState.setText(streaming ? "Экран ағыны (жылдам)" : "Скриншот режимі");
          streamState.setTextColor(streaming ? UiTheme.TEAL_INK : UiTheme.MUTED);

          capture.setText(streaming ? "Ағынды өшіру" : "Экран ағыны");
          UiTheme.styleFlatButton(
              capture,
              streaming ? UiTheme.TEAL_BG : UiTheme.CHIP_BG,
              streaming ? UiTheme.TEAL_BORDER : UiTheme.BORDER,
              streaming ? UiTheme.TEAL_INK : UiTheme.INK,
              12);
          ui.postDelayed(this, 500);
        }
      };

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    prefs = getSharedPreferences("bot", MODE_PRIVATE);

    ScrollView scroll = new ScrollView(this);
    scroll.setBackgroundColor(UiTheme.PAGE_BG);
    scroll.setFillViewport(true);
    scroll.setFitsSystemWindows(true);

    LinearLayout root = new LinearLayout(this);
    root.setOrientation(LinearLayout.VERTICAL);
    root.setPadding(dp(20), dp(22), dp(20), dp(28));
    scroll.addView(root, new ScrollView.LayoutParams(-1, -2));
    setContentView(scroll);

    Window window = getWindow();
    window.setStatusBarColor(UiTheme.PAGE_BG);
    window.setNavigationBarColor(UiTheme.PAGE_BG);
    WindowInsetsController insetsController = window.getInsetsController();
    if (insetsController != null) {
      insetsController.setSystemBarsAppearance(
          WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
              | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS,
          WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
              | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS);
    }

    // 1. Clean Header
    LinearLayout header = new LinearLayout(this);
    header.setOrientation(LinearLayout.HORIZONTAL);
    header.setGravity(Gravity.CENTER_VERTICAL);
    TextView badge = new TextView(this);
    badge.setText("2048");
    badge.setTextSize(14);
    badge.setTypeface(Typeface.DEFAULT_BOLD);
    badge.setTextColor(Color.WHITE);
    badge.setGravity(Gravity.CENTER);
    badge.setBackground(UiTheme.rounded(this, UiTheme.BADGE_GOLD, 0, 12));
    header.addView(badge, new LinearLayout.LayoutParams(dp(48), dp(48)));

    LinearLayout titles = new LinearLayout(this);
    titles.setOrientation(LinearLayout.VERTICAL);
    LinearLayout.LayoutParams titlesLp = new LinearLayout.LayoutParams(0, -2, 1);
    titlesLp.setMarginStart(dp(12));
    TextView title = new TextView(this);
    title.setText("Apex Assistant");
    title.setTextSize(22);
    title.setTypeface(Typeface.DEFAULT_BOLD);
    title.setTextColor(UiTheme.INK);
    titles.addView(title);
    TextView subtitle = new TextView(this);
    subtitle.setText("Идеал жылан • 131072+");
    subtitle.setTextSize(13);
    subtitle.setTextColor(UiTheme.MUTED);
    titles.addView(subtitle);
    header.addView(titles, titlesLp);
    root.addView(header, marginBottom(16));

    // 2. Live Status Card
    LinearLayout statusCard = card();
    statusCard.addView(sectionTitle("КҮЙІ"));
    serviceDot = dot();
    serviceState = valueText();
    statusCard.addView(statusRow("Accessibility қызметі", serviceDot, serviceState));
    statusCard.addView(spaceDivider());
    streamDot = dot();
    streamState = valueText();
    statusCard.addView(statusRow("Тақтаны оқу", streamDot, streamState));
    root.addView(statusCard, marginBottom(14));

    // 3. Quick Actions Card
    LinearLayout actionsCard = card();
    actionsCard.addView(sectionTitle("БАСҚАРУ"));

    Button open = actionButton("▶   2048 ойынын ашу", 50);
    UiTheme.styleFlatButton(open, UiTheme.PRIMARY_BG, UiTheme.PRIMARY_BORDER, Color.WHITE, 12);
    open.setTextSize(16);
    open.setOnClickListener(
        v -> {
          String pkg = prefs.getString("target", "com.androbaby.original2048");
          Intent launch = getPackageManager().getLaunchIntentForPackage(pkg);
          if (launch != null) startActivity(launch);
          else Toast.makeText(this, "Ойын табылмады. Оны өзіңіз ашыңыз.", Toast.LENGTH_LONG).show();
        });
    actionsCard.addView(open, marginBottom(10));

    LinearLayout row = new LinearLayout(this);
    row.setOrientation(LinearLayout.HORIZONTAL);
    Button settings = actionButton("Accessibility", 46);
    UiTheme.styleFlatButton(settings, UiTheme.CHIP_BG, UiTheme.BORDER, UiTheme.INK, 12);
    settings.setOnClickListener(
        v -> startActivity(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)));
    LinearLayout.LayoutParams leftLp = new LinearLayout.LayoutParams(0, dp(46), 1);
    leftLp.setMarginEnd(dp(5));
    row.addView(settings, leftLp);

    capture = actionButton("Экран ағыны", 46);
    UiTheme.styleFlatButton(capture, UiTheme.CHIP_BG, UiTheme.BORDER, UiTheme.INK, 12);
    capture.setOnClickListener(
        v -> {
          if (ScreenCaptureService.getInstance() != null) {
            stopService(new Intent(this, ScreenCaptureService.class));
          } else requestCapture();
        });
    LinearLayout.LayoutParams rightLp = new LinearLayout.LayoutParams(0, dp(46), 1);
    rightLp.setMarginStart(dp(5));
    row.addView(capture, rightLp);
    actionsCard.addView(row, marginBottom(10));

    Button panel = actionButton("Басқару панелін көрсету", 44);
    UiTheme.styleFlatButton(panel, UiTheme.PANEL_BG, UiTheme.BORDER, UiTheme.INK, 12);
    panel.setOnClickListener(
        v -> {
          if (BotService.getInstance() != null) BotService.getInstance().showPanel();
          else
            Toast.makeText(this, "Алдымен Accessibility қызметін қосыңыз", Toast.LENGTH_LONG)
                .show();
        });
    actionsCard.addView(panel);
    root.addView(actionsCard, marginBottom(14));

    // 4. Settings Card
    LinearLayout settingsCard = card();
    settingsCard.addView(sectionTitle("БАПТАУЛАР"));

    LinearLayout undoRow = new LinearLayout(this);
    undoRow.setOrientation(LinearLayout.HORIZONTAL);
    undoRow.setGravity(Gravity.CENTER_VERTICAL);
    LinearLayout undoLabels = new LinearLayout(this);
    undoLabels.setOrientation(LinearLayout.VERTICAL);
    TextView undoTitle = new TextView(this);
    undoTitle.setText("Bot Undo (Apex)");
    undoTitle.setTextSize(15);
    undoTitle.setTypeface(Typeface.DEFAULT_BOLD);
    undoTitle.setTextColor(UiTheme.INK);
    undoLabels.addView(undoTitle);
    TextView undoHint = new TextView(this);
    undoHint.setText("Кедергі плитка үшін авто-Undo (ең көбі 4096)");
    undoHint.setTextSize(12);
    undoHint.setTextColor(UiTheme.MUTED);
    undoLabels.addView(undoHint);
    undoRow.addView(undoLabels, new LinearLayout.LayoutParams(0, -2, 1));

    Switch undo = new Switch(this);
    undo.setContentDescription("Bot Undo");
    undo.setChecked(prefs.getBoolean("reroll", true));
    undo.setOnCheckedChangeListener(
        (b, checked) -> {
          prefs.edit().putBoolean("reroll", checked).apply();
          if (BotService.getInstance() != null)
            BotService.getInstance().pause("Undo setting changed");
        });
    undoRow.addView(undo);
    settingsCard.addView(undoRow);
    settingsCard.addView(spaceDivider());

    TextView pkgLabel = new TextView(this);
    pkgLabel.setText("Нысана ойын (package name)");
    pkgLabel.setTextSize(13);
    pkgLabel.setTypeface(Typeface.DEFAULT_BOLD);
    pkgLabel.setTextColor(UiTheme.INK);
    settingsCard.addView(pkgLabel, marginBottom(6));

    LinearLayout pkgRow = new LinearLayout(this);
    pkgRow.setOrientation(LinearLayout.HORIZONTAL);
    pkgRow.setGravity(Gravity.CENTER_VERTICAL);
    EditText target = new EditText(this);
    target.setSingleLine(true);
    target.setTextSize(13);
    target.setTextColor(UiTheme.INK);
    target.setHintTextColor(UiTheme.FAINT);
    target.setText(prefs.getString("target", "com.androbaby.original2048"));
    target.setHint("com.androbaby.original2048");
    target.setPadding(dp(12), dp(10), dp(12), dp(10));
    target.setBackground(UiTheme.rounded(this, UiTheme.PAGE_BG, UiTheme.BORDER, 10));
    LinearLayout.LayoutParams editLp = new LinearLayout.LayoutParams(0, dp(42), 1);
    editLp.setMarginEnd(dp(8));
    pkgRow.addView(target, editLp);

    Button save = actionButton("Сақтау", 42);
    UiTheme.styleFlatButton(save, UiTheme.PANEL_BG, UiTheme.BORDER, UiTheme.INK, 10);
    save.setPadding(dp(14), 0, dp(14), 0);
    save.setOnClickListener(
        v -> {
          String pkg = target.getText().toString().trim();
          if (!pkg.matches("[a-zA-Z][a-zA-Z0-9_]*(\\.[a-zA-Z0-9_]+)+")) {
            Toast.makeText(this, "Package name қате", Toast.LENGTH_LONG).show();
            return;
          }
          if (BotService.getInstance() != null) BotService.getInstance().pause("Target changed");
          prefs.edit().putString("target", pkg).putBoolean("verified", false).apply();
          Toast.makeText(this, "Сақталды", Toast.LENGTH_SHORT).show();
        });
    pkgRow.addView(save, new LinearLayout.LayoutParams(-2, dp(42)));
    settingsCard.addView(pkgRow);
    root.addView(settingsCard, marginBottom(14));

    // 5. Compact 4-Step Guide Card
    LinearLayout guideCard = card();
    guideCard.addView(sectionTitle("ҚЫСҚАША НҰСҚАУЛЫҚ"));
    TextView guide = new TextView(this);
    guide.setTextSize(13);
    guide.setTextColor(UiTheme.MUTED);
    guide.setLineSpacing(dp(4), 1f);
    guide.setText(
        "1. Accessibility қызметін және жылдам оқу үшін Экран ағынын қосыңыз.\n"
            + "2. Офлайн ойнау үшін Wi-Fi / мобильді интернетті өшіріп, 2048 ойынын ашыңыз.\n"
            + "3. Панельдегі ◎ (Calibrate) → ▤ (Read) арқылы тақтаны растаңыз.\n"
            + "4. ▶ арқылы бастаңыз. ◉ — таза видео режимі (тек таймер + Milestones; қайтару үшін таймерді түртіңіз).");
    guideCard.addView(guide);
    root.addView(guideCard);

    if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
        && getIntent().getBooleanExtra("requestProjection", false)) {
      getIntent().removeExtra("requestProjection");
      root.post(this::requestCapture);
    }
  }

  private LinearLayout card() {
    LinearLayout box = new LinearLayout(this);
    box.setOrientation(LinearLayout.VERTICAL);
    box.setPadding(dp(16), dp(14), dp(16), dp(14));
    box.setBackground(UiTheme.rounded(this, UiTheme.CARD_BG, UiTheme.BORDER_SUBTLE, 14));
    return box;
  }

  private TextView sectionTitle(String text) {
    TextView label = new TextView(this);
    label.setText(text);
    label.setTextSize(11);
    label.setTypeface(Typeface.DEFAULT_BOLD);
    label.setLetterSpacing(0.08f);
    label.setTextColor(UiTheme.TEAL_INK);
    label.setPadding(0, 0, 0, dp(10));
    return label;
  }

  private LinearLayout statusRow(String name, TextView dotView, TextView stateView) {
    LinearLayout row = new LinearLayout(this);
    row.setOrientation(LinearLayout.HORIZONTAL);
    row.setGravity(Gravity.CENTER_VERTICAL);
    TextView label = new TextView(this);
    label.setText(name);
    label.setTextSize(14);
    label.setTextColor(UiTheme.INK);
    row.addView(label, new LinearLayout.LayoutParams(0, -2, 1));
    row.addView(dotView);
    LinearLayout.LayoutParams stateLp = new LinearLayout.LayoutParams(-2, -2);
    stateLp.setMarginStart(dp(6));
    row.addView(stateView, stateLp);
    return row;
  }

  private TextView dot() {
    TextView d = new TextView(this);
    d.setText("●");
    d.setTextSize(11);
    return d;
  }

  private TextView valueText() {
    TextView v = new TextView(this);
    v.setTextSize(13);
    v.setTypeface(Typeface.DEFAULT_BOLD);
    return v;
  }

  private Button actionButton(String text, int heightDp) {
    Button button = new Button(this);
    button.setText(text);
    button.setTextSize(14);
    button.setTypeface(Typeface.DEFAULT_BOLD);
    button.setMinHeight(0);
    button.setMinimumHeight(dp(heightDp));
    button.setLayoutParams(new LinearLayout.LayoutParams(-1, dp(heightDp)));
    return button;
  }

  private View spaceDivider() {
    View line = UiTheme.divider(this);
    LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, dp(1));
    lp.setMargins(0, dp(10), 0, dp(10));
    line.setLayoutParams(lp);
    return line;
  }

  private LinearLayout.LayoutParams marginBottom(int bottomDp) {
    LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
    lp.bottomMargin = dp(bottomDp);
    return lp;
  }

  private int dp(int value) {
    return UiTheme.dp(this, value);
  }

  private void requestCapture() {
    if (BotService.getInstance() != null) BotService.getInstance().pause("Enabling screen stream");
    android.media.projection.MediaProjectionManager manager =
        getSystemService(android.media.projection.MediaProjectionManager.class);
    Intent request =
        android.os.Build.VERSION.SDK_INT >= 34
            ? manager.createScreenCaptureIntent(
                android.media.projection.MediaProjectionConfig.createConfigForDefaultDisplay())
            : manager.createScreenCaptureIntent();
    startActivityForResult(request, CAPTURE_REQUEST);
  }

  @Override
  protected void onActivityResult(int requestCode, int resultCode, Intent data) {
    super.onActivityResult(requestCode, resultCode, data);
    if (requestCode != CAPTURE_REQUEST) return;
    if (resultCode == RESULT_OK && data != null) {
      startForegroundService(
          new Intent(this, ScreenCaptureService.class)
              .putExtra("resultCode", resultCode)
              .putExtra("consent", data));
      Toast.makeText(this, "Экран ағыны қосылды", Toast.LENGTH_SHORT).show();
    } else Toast.makeText(this, "Экран ағынына рұқсат берілмеді.", Toast.LENGTH_LONG).show();
  }

  @Override
  protected void onResume() {
    super.onResume();
    ui.removeCallbacks(refresh);
    refresh.run();
  }

  @Override
  protected void onPause() {
    ui.removeCallbacks(refresh);
    super.onPause();
  }
}
