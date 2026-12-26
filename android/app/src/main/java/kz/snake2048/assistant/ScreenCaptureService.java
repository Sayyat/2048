package kz.snake2048.assistant;

import android.app.*;
import android.content.*;
import android.content.pm.ServiceInfo;
import android.graphics.*;
import android.hardware.display.*;
import android.media.*;
import android.media.projection.*;
import android.os.*;
import android.view.Display;
import android.view.WindowManager;
import java.nio.*;

/** Keeps one latest ImageReader frame. Only requested, stable boards become bitmaps. */
public final class ScreenCaptureService extends Service {
  static final String STOP = "kz.snake2048.assistant.STOP_CAPTURE";
  private static volatile ScreenCaptureService instance;
  private final Handler main = new Handler(Looper.getMainLooper());
  private HandlerThread thread;
  private Handler frames;
  private MediaProjection projection;
  private VirtualDisplay display;
  private ImageReader images;
  private Image latest;
  private Pending pending;
  private int width, height;
  private long sequence, frameNanos;
  volatile long receivedFrames, deliveredFrames, lastFrameAgeMs;
  private boolean connected;

  interface Callback {
    void done(Bitmap screen, String error);
  }

  private static final class Pending {
    final Rect board;
    final Callback callback;
    final FrameStability stability;
    final long deadline = System.nanoTime() + 3_000_000_000L;
    long seenSequence = -1;
    Runnable check;

    Pending(Rect board, long minimumFrameNanos, Callback callback) {
      this.board = new Rect(board);
      this.callback = callback;
      stability = new FrameStability(minimumFrameNanos);
    }
  }

  static ScreenCaptureService getInstance() {
    return instance;
  }

  private final MediaProjection.Callback stopped =
      new MediaProjection.Callback() {
        @Override
        public void onStop() {
          stopSelf();
        }

        @Override
        public void onCapturedContentResize(int capturedWidth, int capturedHeight) {
          if (capturedWidth != width || capturedHeight != height) stopSelf();
        }
      };

  private Rect displayBounds() {
    Context windowContext =
        createDisplayContext(
                getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY))
            .createWindowContext(WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, null);
    return windowContext
        .getSystemService(WindowManager.class)
        .getMaximumWindowMetrics()
        .getBounds();
  }

  @Override
  public int onStartCommand(Intent intent, int flags, int startId) {
    if (intent == null || STOP.equals(intent.getAction())) {
      stopSelf();
      return START_NOT_STICKY;
    }
    if (projection != null) return START_NOT_STICKY;
    NotificationManager notifications = getSystemService(NotificationManager.class);
    notifications.createNotificationChannel(
        new NotificationChannel(
            "screen_capture", "Экран ағыны", NotificationManager.IMPORTANCE_LOW));
    PendingIntent open =
        PendingIntent.getActivity(
            this,
            0,
            new Intent(this, MainActivity.class),
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    PendingIntent stop =
        PendingIntent.getService(
            this,
            1,
            new Intent(this, ScreenCaptureService.class).setAction(STOP),
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    Notification notification =
        new Notification.Builder(this, "screen_capture")
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentTitle("2048 / Экран ағыны")
            .setContentText("Тақта телефонда өңделеді")
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(new Notification.Action.Builder(null, "Тоқтату", stop).build())
            .build();
    startForeground(2048, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);
    try {
      Intent consent = intent.getParcelableExtra("consent");
      if (consent == null
          || intent.getIntExtra("resultCode", Activity.RESULT_CANCELED) != Activity.RESULT_OK)
        throw new IllegalArgumentException("Screen capture permission missing");
      projection =
          getSystemService(MediaProjectionManager.class)
              .getMediaProjection(Activity.RESULT_OK, consent);
      projection.registerCallback(stopped, main);
      Rect bounds = displayBounds();
      width = bounds.width();
      height = bounds.height();
      thread = new HandlerThread("2048 screen frames");
      thread.start();
      frames = new Handler(thread.getLooper());
      images = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 3);
      images.setOnImageAvailableListener(
          reader -> {
            try {
              drainLatest();
              pump();
            } catch (RuntimeException error) {
              failAndStop("Screen stream: " + error.getMessage());
            }
          },
          frames);
      display =
          projection.createVirtualDisplay(
              "2048 screen",
              width,
              height,
              getResources().getConfiguration().densityDpi,
              DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
              images.getSurface(),
              null,
              frames);
      connected = true;
      instance = this;
    } catch (RuntimeException error) {
      BotService bot = BotService.getInstance();
      if (bot != null) bot.pause("Screen stream unavailable: " + error.getMessage());
      stopSelf();
    }
    return START_NOT_STICKY;
  }

  void request(Rect board, long minimumFrameNanos, Callback callback) {
    Handler worker = frames;
    if (worker == null) {
      callback.done(null, "Screen stream stopped");
      return;
    }
    worker.post(
        () -> {
          if (pending != null) {
            main.post(() -> callback.done(null, "Screen stream busy"));
            return;
          }
          if (!new Rect(0, 0, width, height).contains(board) || board.isEmpty()) {
            main.post(() -> callback.done(null, "Screen size changed; recalibrate"));
            return;
          }
          pending = new Pending(board, minimumFrameNanos, callback);
          pending.check =
              () -> {
                try {
                  drainLatest();
                  pump();
                } catch (RuntimeException error) {
                  failAndStop("Screen stream: " + error.getMessage());
                }
              };
          pending.check.run();
        });
  }

  void cancelPending() {
    Handler worker = frames;
    if (worker != null) worker.post(() -> finish(null, "Screen read canceled"));
  }

  private void drainLatest() {
    Image next = images.acquireLatestImage();
    if (next == null) return;
    if (latest != null) latest.close();
    latest = next;
    long now = System.nanoTime(), timestamp = next.getTimestamp();
    // Display buffers use monotonic time. Fall back to arrival time for producers
    // using a different timestamp origin; the board must still pass the quiet gate.
    frameNanos =
        timestamp > 0 && now >= timestamp && now - timestamp < 5_000_000_000L ? timestamp : now;
    sequence++;
    receivedFrames++;
  }

  private int[] pixels(Rect area) {
    Image.Plane plane = latest.getPlanes()[0];
    if (latest.getWidth() != width || latest.getHeight() != height || plane.getPixelStride() != 4)
      throw new IllegalStateException("Screen size/format changed; restart screen capture");
    IntBuffer source = plane.getBuffer().duplicate().order(ByteOrder.nativeOrder()).asIntBuffer();
    int stride = plane.getRowStride() / 4;
    int[] result = new int[area.width() * area.height()];
    for (int row = 0; row < area.height(); row++) {
      source.position((area.top + row) * stride + area.left);
      source.get(result, row * area.width(), area.width());
    }
    return result;
  }

  private void pump() {
    Pending request = pending;
    if (request == null) return;
    frames.removeCallbacks(request.check);
    long now = System.nanoTime();
    if (now >= request.deadline) {
      finish(null, "No fresh stable screen frame; restart screen capture");
      return;
    }
    if (latest != null && request.seenSequence != sequence) {
      request.stability.observe(pixels(request.board), frameNanos, now);
      request.seenSequence = sequence;
    }
    if (latest != null && request.stability.stable(now)) {
      int[] data = request.stability.stablePixels(now);
      Bitmap bitmap =
          Bitmap.createBitmap(
              request.board.width(), request.board.height(), Bitmap.Config.ARGB_8888);
      // ImageReader's RGBA words are native bitmap bytes, not Java Color ints.
      bitmap.copyPixelsFromBuffer(IntBuffer.wrap(data));
      deliveredFrames++;
      lastFrameAgeMs = Math.max(0, (now - frameNanos) / 1_000_000);
      finish(bitmap, null);
    } else {
      long waitMs = Math.max(1, request.stability.remainingNanos(now) / 1_000_000);
      frames.postDelayed(request.check, Math.min(32, waitMs));
    }
  }

  private void finish(Bitmap bitmap, String error) {
    Pending request = pending;
    if (request == null) {
      if (bitmap != null) bitmap.recycle();
      return;
    }
    frames.removeCallbacks(request.check);
    pending = null;
    main.post(() -> request.callback.done(bitmap, error));
  }

  private void failAndStop(String error) {
    finish(null, error);
    main.post(this::stopSelf);
  }

  @Override
  public void onConfigurationChanged(android.content.res.Configuration configuration) {
    super.onConfigurationChanged(configuration);
    Rect bounds = displayBounds();
    if (bounds.width() != width || bounds.height() != height) stopSelf();
  }

  @Override
  public void onDestroy() {
    if (instance == this) instance = null;
    if (connected) {
      BotService bot = BotService.getInstance();
      if (bot != null) bot.onScreenCaptureStopped();
    }
    if (frames != null)
      frames.post(
          () -> {
            finish(null, "Screen stream stopped");
            if (latest != null) {
              latest.close();
              latest = null;
            }
            if (display != null) display.release();
            if (images != null) images.close();
            if (projection != null) {
              projection.unregisterCallback(stopped);
              projection.stop();
            }
            thread.quitSafely();
          });
    else if (projection != null) {
      projection.unregisterCallback(stopped);
      projection.stop();
    }
    stopForeground(STOP_FOREGROUND_REMOVE);
    super.onDestroy();
  }

  @Override
  public IBinder onBind(Intent intent) {
    return null;
  }
}
