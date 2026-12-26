package kz.snake2048.assistant;

import android.content.Context;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.util.TypedValue;
import android.view.Gravity;
import android.widget.LinearLayout;
import android.widget.TextView;
import org.json.JSONArray;
import org.json.JSONObject;

/** Row-major board of accepted spawn values, independent of the preferred plan. */
final class PlanGrid extends LinearLayout {
  static final int[] FILLS = {0xFFF3ECE2, 0xFFDBEAFE, 0xFFFEF3C7, 0xFFEDE9FE};
  static final int[] INKS = {0xFF9C8F82, 0xFF1D4ED8, 0xFFB45309, 0xFF6D28D9};
  private static final String[] LABELS = {"", "2", "4", "2/4"};
  private final TextView[] cells = new TextView[16];
  private int target = -1;

  PlanGrid(Context context) {
    super(context);
    setOrientation(VERTICAL);
    int pad = dp(3);
    setPadding(pad, pad, pad, pad);
    setBackground(UiTheme.rounded(context, UiTheme.TRAY_BG, 0, 8));
    setContentDescription("Жоспарлар: 4 жол, 4 баған");
    for (int row = 0; row < 4; row++) {
      LinearLayout line = new LinearLayout(context);
      addView(line, new LayoutParams(LayoutParams.MATCH_PARENT, 0, 1));
      for (int col = 0; col < 4; col++) {
        TextView cell = new TextView(context);
        cell.setGravity(Gravity.CENTER);
        cell.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        cell.setAutoSizeTextTypeUniformWithConfiguration(9, 15, 1, TypedValue.COMPLEX_UNIT_SP);
        LayoutParams lp = new LayoutParams(0, LayoutParams.MATCH_PARENT, 1);
        int gap = dp(2);
        lp.setMargins(gap, gap, gap, gap);
        line.addView(cell, lp);
        cells[row * 4 + col] = cell;
      }
    }
    showPlans(null);
  }

  void showPlans(JSONArray plans) {
    int[] mask = new int[16];
    if (plans != null) {
      for (int i = 0; i < plans.length(); i++) {
        JSONObject plan = plans.optJSONObject(i);
        if (plan == null) continue;
        int cell = plan.optInt("cell", -1), tile = plan.optInt("tile");
        if (cell >= 0 && cell < 16) {
          if (tile == 2) mask[cell] |= 1;
          if (tile == 4) mask[cell] |= 2;
        }
      }
    }
    for (int i = 0; i < 16; i++) {
      cells[i].setText(LABELS[mask[i]]);
      cells[i].setTextColor(INKS[mask[i]]);
      GradientDrawable shape = UiTheme.rounded(getContext(), FILLS[mask[i]], 0, 5);
      if (i == target) shape.setStroke(dp(2), StrategyView.ACCENT);
      cells[i].setBackground(shape);
      cells[i].setContentDescription(
          (i / 4 + 1)
              + " жол, "
              + (i % 4 + 1)
              + " баған: "
              + (mask[i] == 0 ? "жоспар жоқ" : LABELS[mask[i]]));
    }
  }

  void showTarget(int cell, JSONArray plans) {
    target = cell;
    showPlans(plans);
  }

  String[] labels() {
    String[] labels = new String[16];
    for (int i = 0; i < 16; i++) labels[i] = cells[i].getText().toString();
    return labels;
  }

  static GradientDrawable background(Context context, int color) {
    return UiTheme.rounded(context, color, UiTheme.BORDER, 10);
  }

  private int dp(int value) {
    return Math.round(value * getResources().getDisplayMetrics().density);
  }
}
