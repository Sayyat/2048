package kz.snake2048.assistant;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.view.View;
import android.widget.Button;

/** Shared warm 2048 palette and flat rounded surfaces for the Android app and overlays. */
final class UiTheme {
  static final int PAGE_BG = 0xFFFAF8EF;
  static final int PANEL_BG = 0xFFF5F0E6;
  static final int CARD_BG = 0xFFFFFFFF;
  static final int TRAY_BG = 0xFFE6DDD0;
  static final int CHIP_BG = 0xFFFAF8EF;
  static final int PILL_BG = 0xFFEAE2D6;
  static final int BORDER = 0xFFDDD2C3;
  static final int BORDER_SUBTLE = 0xFFE8DFD3;
  static final int DIVIDER = 0xFFE5DBCE;

  static final int INK = 0xFF4A423A;
  static final int MUTED = 0xFF8C7E70;
  static final int FAINT = 0xFFA89C8E;

  static final int PRIMARY_BG = 0xFF8F7A66;
  static final int PRIMARY_BORDER = 0xFF7D6957;
  static final int BADGE_GOLD = 0xFFEDC22E;

  static final int GREEN_INK = 0xFF15803D;
  static final int GREEN_BG = 0xFFE6F4EC;
  static final int GREEN_BORDER = 0xFFBBDDC8;

  static final int RED_INK = 0xFFB91C1C;
  static final int RED_BG = 0xFFFDECEC;
  static final int RED_BORDER = 0xFFF3C4C4;

  static final int TEAL_INK = StrategyView.ACCENT;
  static final int TEAL_BG = 0xFFE6F4F1;
  static final int TEAL_BORDER = 0xFFB5DCD5;

  static final int OFF_BG = 0xFFEBE4D8;
  static final int OFF_BORDER = 0xFFD9CFC0;

  static final int RIPPLE = 0x1F776E65;

  private UiTheme() {}

  static int dp(Context context, int value) {
    return Math.round(value * context.getResources().getDisplayMetrics().density);
  }

  static GradientDrawable rounded(Context context, int fill, int stroke, int radiusDp) {
    GradientDrawable shape = new GradientDrawable();
    shape.setColor(fill);
    shape.setCornerRadius(radiusDp * context.getResources().getDisplayMetrics().density);
    if (stroke != 0) shape.setStroke(Math.max(1, dp(context, 1)), stroke);
    return shape;
  }

  static RippleDrawable buttonBg(Context context, int fill, int stroke, int radiusDp) {
    return new RippleDrawable(
        ColorStateList.valueOf(RIPPLE), rounded(context, fill, stroke, radiusDp), null);
  }

  static void styleFlatButton(Button button, int fill, int stroke, int ink, int radiusDp) {
    button.setStateListAnimator(null);
    button.setElevation(0f);
    button.setAllCaps(false);
    button.setTextColor(ink);
    button.setBackground(buttonBg(button.getContext(), fill, stroke, radiusDp));
  }

  static View divider(Context context) {
    View line = new View(context);
    line.setBackgroundColor(DIVIDER);
    return line;
  }
}
