package kz.snake2048.assistant;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Toast;

/** Touches are saved in screen coordinates; drawing and button hit tests use local coordinates. */
final class CalibrationOverlay extends View {
  interface Listener {
    void finished(Calibration value);
  }

  private final Listener listener;
  private final int screenWidth, screenHeight;
  private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
  private final int[] origin = new int[2];
  private final RectF cancel = new RectF(), skipUndo = new RectF();
  private int step;
  private float left, top, right, bottom;

  CalibrationOverlay(Context context, int width, int height, Listener listener) {
    super(context);
    screenWidth = width;
    screenHeight = height;
    this.listener = listener;
    setContentDescription("Calibrate: top left, bottom right, Undo");
  }

  private float dp(float value) {
    return value * getResources().getDisplayMetrics().density;
  }

  private void locateControls() {
    getLocationOnScreen(origin);
    WindowInsets insets = getRootWindowInsets();
    int safeTop =
        insets == null
            ? 0
            : insets.getInsetsIgnoringVisibility(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout())
                .top;
    float buttonTop = Math.max(0, safeTop - origin[1]) + dp(8);
    cancel.set(dp(8), buttonTop, dp(112), buttonTop + dp(48));
    skipUndo.set(getWidth() - dp(128), buttonTop, getWidth() - dp(8), buttonTop + dp(48));
  }

  private void drawButton(Canvas canvas, RectF bounds, String text) {
    paint.setStyle(Paint.Style.FILL);
    paint.setColor(0xCC0F172A);
    canvas.drawRoundRect(bounds, dp(8), dp(8), paint);
    paint.setColor(0xFFFFFFFF);
    paint.setTextAlign(Paint.Align.CENTER);
    paint.setTextSize(dp(16));
    canvas.drawText(
        text, bounds.centerX(), bounds.centerY() - (paint.ascent() + paint.descent()) / 2, paint);
  }

  @Override
  protected void onDraw(Canvas canvas) {
    locateControls();
    canvas.drawColor(0x33000000);
    drawButton(canvas, cancel, "Cancel");
    if (step == 2) drawButton(canvas, skipUndo, "Skip Undo");
    paint.setTextAlign(Paint.Align.LEFT);
    paint.setColor(0xFFFFFFFF);
    paint.setTextSize(dp(20));
    String title = step == 0 ? "1/3 · TOP LEFT" : step == 1 ? "2/3 · BOTTOM RIGHT" : "3/3 · UNDO";
    canvas.drawText(title, dp(16), cancel.bottom + dp(30), paint);
    paint.setTextSize(dp(14));
    canvas.drawText(
        step == 2 ? "Undo батырмасының ортасын түртіңіз" : "Тақтаның сыртқы бұрышын түртіңіз",
        dp(16),
        cancel.bottom + dp(52),
        paint);
    paint.setColor(0xFF00FF00);
    paint.setStyle(Paint.Style.STROKE);
    paint.setStrokeWidth(dp(2));
    // Raw coordinates cannot be drawn directly on a View whose window has an inset.
    if (step >= 1) canvas.drawCircle(left - origin[0], top - origin[1], dp(5), paint);
    if (step >= 2)
      canvas.drawRect(
          left - origin[0], top - origin[1], right - origin[0], bottom - origin[1], paint);
    paint.setStyle(Paint.Style.FILL);
  }

  @Override
  public boolean onTouchEvent(MotionEvent event) {
    if (event.getAction() != MotionEvent.ACTION_UP) return true;
    performClick();
    locateControls();
    if (cancel.contains(event.getX(), event.getY())) {
      listener.finished(null);
      return true;
    }
    float x = event.getRawX(), y = event.getRawY();
    if (step == 0) {
      left = x;
      top = y;
      step = 1;
    } else if (step == 1) {
      right = x;
      bottom = y;
      Calibration candidate =
          new Calibration(
              new Rect(Math.round(left), Math.round(top), Math.round(right), Math.round(bottom)),
              -1,
              -1,
              screenWidth,
              screenHeight);
      if (candidate.valid(screenWidth, screenHeight)) step = 2;
      else {
        Toast.makeText(getContext(), "4×4 шаршының бұрыштарын белгілеңіз", Toast.LENGTH_LONG)
            .show();
        step = 0;
      }
    } else {
      boolean skip = skipUndo.contains(event.getX(), event.getY());
      listener.finished(
          new Calibration(
              new Rect(Math.round(left), Math.round(top), Math.round(right), Math.round(bottom)),
              skip ? -1 : Math.round(x),
              skip ? -1 : Math.round(y),
              screenWidth,
              screenHeight));
    }
    invalidate();
    return true;
  }

  @Override
  public boolean performClick() {
    super.performClick();
    return true;
  }
}
