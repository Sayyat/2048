package kz.snake2048.assistant;

import android.graphics.*;
import com.google.mlkit.vision.common.InputImage;
import com.google.mlkit.vision.text.*;
import com.google.mlkit.vision.text.latin.TextRecognizerOptions;

final class BoardReader implements AutoCloseable {
  interface Callback {
    void done(int[] tiles, String error);
  }

  private final TextRecognizer recognizer =
      TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS);
  private Rect continueBounds;
  private int expectedTerminalCell = -1;
  private int[] terminalSpawn;
  private final TileVisualCache visualCache = new TileVisualCache(16 * 1024 * 1024);
  private int[] visualGeometry, pendingTiles;
  private int[][] pendingPixels;
  private long readSerial;
  long frames, fastFrames, partialFrames, cachedCells, ocrFrames, ocrCalls;
  boolean lastReadFast;
  private boolean forceFullOcr;

  void requireFullOcr() {
    discardVisualIdentities();
    forceFullOcr = true;
  }

  void discardVisualIdentities() {
    visualCache.clear();
    visualGeometry = pendingTiles = null;
    pendingPixels = null;
    readSerial++;
  }

  void clearVisualCache() {
    discardVisualIdentities();
    frames = fastFrames = partialFrames = cachedCells = ocrFrames = ocrCalls = 0;
    lastReadFast = false;
    forceFullOcr = false;
  }

  int cacheBytes() {
    return visualCache.bytes();
  }

  void acceptVerifiedBoard(int[] tiles) {
    if (pendingPixels != null && java.util.Arrays.equals(pendingTiles, tiles))
      visualCache.remember(tiles, pendingPixels);
    pendingPixels = null;
    pendingTiles = null;
    forceFullOcr = false;
  }

  private int[][] cellPixels(Bitmap screen, Calibration calibration) {
    Rect r = calibration.board;
    int[] geometry = {screen.getWidth(), screen.getHeight(), r.left, r.top, r.right, r.bottom};
    if (!java.util.Arrays.equals(visualGeometry, geometry)) {
      visualCache.clear();
      visualGeometry = geometry;
    }
    int[][] pixels = new int[16][];
    for (int i = 0; i < 16; i++) {
      int left = r.left + i % 4 * r.width() / 4;
      int right = r.left + (i % 4 + 1) * r.width() / 4;
      int top = r.top + i / 4 * r.height() / 4;
      int bottom = r.top + (i / 4 + 1) * r.height() / 4;
      int mx = Math.max(1, (right - left) * 6 / 100);
      int my = Math.max(1, (bottom - top) * 6 / 100);
      int width = right - left - 2 * mx, height = bottom - top - 2 * my;
      pixels[i] = new int[width * height + 2];
      pixels[i][0] = width;
      pixels[i][1] = height;
      screen.getPixels(pixels[i], 2, width, left + mx, top + my, width, height);
    }
    return pixels;
  }

  void expectTerminalCell(int cell) {
    expectedTerminalCell = cell;
    terminalSpawn = null;
  }

  int[] terminalSpawn() {
    return terminalSpawn == null ? null : terminalSpawn.clone();
  }

  PointF continueTarget(Rect board) {
    Rect text = continueBounds;
    return text == null
        ? new PointF(board.exactCenterX(), board.top + board.height() * 0.64f)
        : new PointF(board.left + text.exactCenterX(), board.top + text.exactCenterY());
  }

  private String overlay(Text text) {
    continueBounds = null;
    for (Text.TextBlock block : text.getTextBlocks())
      for (Text.Line line : block.getLines())
        if (line.getText()
            .toLowerCase(java.util.Locale.ROOT)
            .replaceAll("[^a-z]", "")
            .contains("taptocontinue")) continueBounds = line.getBoundingBox();
    return ScreenMarkers.overlay(text.getText());
  }

  void read(Bitmap screen, Calibration calibration, Callback callback) {
    read(screen, calibration, false, callback);
  }

  void read(Bitmap screen, Calibration calibration, boolean useVisualCache, Callback callback) {
    long serial = ++readSerial;
    pendingPixels = null;
    pendingTiles = null;
    frames++;
    lastReadFast = false;
    terminalSpawn = null;
    if (!calibration.valid(screen.getWidth(), screen.getHeight())) {
      screen.recycle();
      callback.done(null, "Screen size changed; recalibrate");
      return;
    }
    final int[][] pixels = useVisualCache ? cellPixels(screen, calibration) : null;
    final int[] known = pixels == null ? null : visualCache.recognizeCells(pixels);
    int count = 0;
    if (known != null) for (int tile : known) if (tile >= 0) count++;
    cachedCells += count;
    if (count > 0 && count < 16) partialFrames++;
    if (pixels != null) {
      if (count == 16 && !forceFullOcr) {
        fastFrames++;
        lastReadFast = true;
        screen.recycle();
        int occupied = 0;
        for (int tile : known) if (tile != 0) occupied++;
        callback.done(
            occupied >= 2 ? known : null, occupied >= 2 ? null : "No complete 2048 board found");
        return;
      }
    }
    ocrFrames++;
    Callback observed =
        (tiles, error) -> {
          if (serial == readSerial && error != null && useVisualCache) forceFullOcr = true;
          if (serial == readSerial && error == null && pixels != null) {
            pendingPixels = pixels;
            pendingTiles = tiles.clone();
          }
          callback.done(tiles, error);
        };
    Rect r = calibration.board;
    Bitmap board = Bitmap.createBitmap(screen, r.left, r.top, r.width(), r.height());
    if (board != screen) screen.recycle();
    boolean scaled = useVisualCache && !forceFullOcr && board.getWidth() > 640;
    Bitmap analysis =
        scaled
            ? Bitmap.createScaledBitmap(
                board,
                640,
                Math.max(1, Math.round(board.getHeight() * 640f / board.getWidth())),
                true)
            : board;
    final float scaleX = board.getWidth() / (float) analysis.getWidth();
    final float scaleY = board.getHeight() / (float) analysis.getHeight();
    ocrCalls++;
    recognizer
        .process(InputImage.fromBitmap(analysis, 0))
        .addOnSuccessListener(
            result -> {
              if (analysis != board) analysis.recycle();
              String overlay = overlay(result);
              if (continueBounds != null)
                continueBounds =
                    new Rect(
                        Math.round(continueBounds.left * scaleX),
                            Math.round(continueBounds.top * scaleY),
                        Math.round(continueBounds.right * scaleX),
                            Math.round(continueBounds.bottom * scaleY));
              if ("GAME_OVER".equals(overlay)
                  && expectedTerminalCell >= 0
                  && expectedTerminalCell < 16) {
                readTerminalSpawn(board, expectedTerminalCell, observed);
              } else if (overlay != null) {
                board.recycle();
                observed.done(null, overlay);
              } else readGlobalCells(board, result, known, scaleX, scaleY, observed);
            })
        .addOnFailureListener(
            e -> {
              if (analysis != board) analysis.recycle();
              board.recycle();
              observed.done(null, "OCR: " + e.getMessage());
            });
  }

  // Read only the one new cell predicted by our last owned swipe. Hidden
  // cells are never OCR guesses; Rust validates the fifteen known cells.
  private void readTerminalSpawn(Bitmap board, int index, Callback callback) {
    int cw = board.getWidth() / 4, ch = board.getHeight() / 4;
    int mx = Math.max(1, cw * 6 / 100), my = Math.max(1, ch * 6 / 100);
    Bitmap cell =
        Bitmap.createBitmap(
            board, index % 4 * cw + mx, index / 4 * ch + my, cw - 2 * mx, ch - 2 * my);
    ocrCalls++;
    recognizer
        .process(InputImage.fromBitmap(cell, 0))
        .addOnSuccessListener(
            result -> {
              String error = "Uncertain final tile; Read again";
              try {
                java.util.List<TileTokens.Token> tokens = new java.util.ArrayList<>();
                for (Text.TextBlock block : result.getTextBlocks())
                  for (Text.Line line : block.getLines())
                    for (Text.Element element : line.getElements()) {
                      Rect r = element.getBoundingBox();
                      if (r == null) throw new IllegalArgumentException("Missing bounds");
                      tokens.add(
                          new TileTokens.Token(
                              element.getText(), r.left, r.top, r.right, r.bottom));
                    }
                int tile = tileValue(TileTokens.digits(tokens), index);
                if (tile == 2 || tile == 4) {
                  terminalSpawn = new int[] {index, tile};
                  error = "GAME_OVER";
                }
              } catch (Exception ignored) {
              }
              cell.recycle();
              board.recycle();
              callback.done(null, error);
            })
        .addOnFailureListener(
            error -> {
              cell.recycle();
              board.recycle();
              callback.done(null, "OCR: " + error.getMessage());
            });
  }

  // ML Kit may merge adjacent numbers. Crop before recognition so each result
  // belongs to exactly one tile, including long values such as 16384.
  private void readGlobalCells(
      Bitmap board, Text result, int[] known, float scaleX, float scaleY, Callback callback) {
    @SuppressWarnings("unchecked")
    java.util.List<TileTokens.Token>[] cells = new java.util.List[16];
    for (int i = 0; i < 16; i++) cells[i] = new java.util.ArrayList<>();
    boolean[] fallback = new boolean[16];
    int[] values = new int[16];
    float cw = board.getWidth() / 4f, ch = board.getHeight() / 4f;
    for (Text.TextBlock block : result.getTextBlocks())
      for (Text.Line line : block.getLines())
        for (Text.Element element : line.getElements()) {
          Rect bounds = element.getBoundingBox();
          Rect r =
              bounds == null
                  ? null
                  : new Rect(
                      Math.round(bounds.left * scaleX),
                      Math.round(bounds.top * scaleY),
                      Math.round(bounds.right * scaleX),
                      Math.round(bounds.bottom * scaleY));
          if (r == null) {
            java.util.Arrays.fill(fallback, true);
            continue;
          }
          int col = (int) (r.exactCenterX() / cw), row = (int) (r.exactCenterY() / ch);
          if (col < 0 || col >= 4 || row < 0 || row >= 4) {
            java.util.Arrays.fill(fallback, true);
            continue;
          }
          if (r.left < (col + 0.04) * cw
              || r.right > (col + 0.96) * cw
              || r.top < (row + 0.04) * ch
              || r.bottom > (row + 0.96) * ch) {
            // A word crossing cells must be read from individual cell crops.
            for (int i = 0; i < 16; i++)
              if (r.right > (i % 4) * cw
                  && r.left < (i % 4 + 1) * cw
                  && r.bottom > (i / 4) * ch
                  && r.top < (i / 4 + 1) * ch) fallback[i] = true;
          } else
            cells[row * 4 + col].add(
                new TileTokens.Token(element.getText(), r.left, r.top, r.right, r.bottom));
        }
    for (int i = 0; i < 16; i++) {
      if (fallback[i]) continue;
      try {
        String digits = TileTokens.digits(cells[i]);
        if (digits.isEmpty()) {
          fallback[i] = hasInk(board, i);
          continue;
        }
        values[i] = tileValue(digits, i);
      } catch (Exception e) {
        fallback[i] = true;
      }
    }
    boolean conflict = false;
    if (known != null) {
      for (int i = 0; i < 16; i++)
        if (known[i] >= 0 && !fallback[i] && known[i] != values[i]) conflict = true;
      if (conflict) visualCache.clear();
      else
        for (int i = 0; i < 16; i++)
          if (known[i] >= 0) {
            values[i] = known[i];
            fallback[i] = false;
          }
    }
    readCell(board, 0, values, fallback, callback);
  }

  private static int tileValue(String digits, int index) {
    if (!digits.matches("[0-9]{1,10}"))
      throw new IllegalArgumentException("Uncertain cell " + (index + 1) + ": " + digits);
    long value = Long.parseLong(digits);
    if (value < 2 || value > 1073741824L || (value & (value - 1)) != 0)
      throw new IllegalArgumentException("Invalid tile in cell " + (index + 1) + ": " + digits);
    return (int) value;
  }

  private void readCell(
      Bitmap board, int index, int[] values, boolean[] fallback, Callback callback) {
    while (index < 16 && !fallback[index]) index++;
    if (index == 16) {
      int occupied = 0;
      for (int v : values) if (v != 0) occupied++;
      board.recycle();
      callback.done(
          occupied >= 2 ? values : null, occupied >= 2 ? null : "No complete 2048 board found");
      return;
    }
    final int cellIndex = index;
    int left = index % 4 * board.getWidth() / 4, right = (index % 4 + 1) * board.getWidth() / 4;
    int top = index / 4 * board.getHeight() / 4, bottom = (index / 4 + 1) * board.getHeight() / 4;
    int mx = Math.max(1, (right - left) * 6 / 100), my = Math.max(1, (bottom - top) * 6 / 100);
    Bitmap cell =
        Bitmap.createBitmap(
            board, left + mx, top + my, right - left - 2 * mx, bottom - top - 2 * my);
    ocrCalls++;
    recognizer
        .process(InputImage.fromBitmap(cell, 0))
        .addOnSuccessListener(
            result -> {
              String error = null;
              try {
                java.util.List<TileTokens.Token> tokens = new java.util.ArrayList<>();
                for (Text.TextBlock block : result.getTextBlocks())
                  for (Text.Line line : block.getLines())
                    for (Text.Element element : line.getElements()) {
                      Rect bounds = element.getBoundingBox();
                      if (bounds == null) throw new IllegalArgumentException("Missing OCR bounds");
                      tokens.add(
                          new TileTokens.Token(
                              element.getText(),
                              bounds.left,
                              bounds.top,
                              bounds.right,
                              bounds.bottom));
                    }
                String digits = TileTokens.digits(tokens);
                if (digits.isEmpty()) {
                  if (hasInk(board, cellIndex))
                    throw new IllegalArgumentException(
                        "Unreadable occupied cell " + (cellIndex + 1) + "; Read again");
                } else {
                  values[cellIndex] = tileValue(digits, cellIndex);
                }
              } catch (Exception e) {
                error = e.getMessage();
              }
              if (error != null) saveDiagnostic(cellIndex, cell, result);
              cell.recycle();
              if (error != null) {
                detectTerminal(board, error, callback);
              } else readCell(board, cellIndex + 1, values, fallback, callback);
            })
        .addOnFailureListener(
            e -> {
              cell.recycle();
              board.recycle();
              callback.done(null, "OCR: " + e.getMessage());
            });
  }

  private void detectTerminal(Bitmap board, String originalError, Callback callback) {
    ocrCalls++;
    recognizer
        .process(InputImage.fromBitmap(board, 0))
        .addOnSuccessListener(
            result -> {
              board.recycle();
              String overlay = overlay(result);
              callback.done(null, overlay != null ? overlay : originalError);
            })
        .addOnFailureListener(
            e -> {
              board.recycle();
              callback.done(null, originalError);
            });
  }

  private void saveDiagnostic(int index, Bitmap cell, Text text) {
    BotService owner = BotService.getInstance();
    if (owner == null) return;
    try {
      org.json.JSONArray elements = new org.json.JSONArray();
      for (Text.TextBlock block : text.getTextBlocks())
        for (Text.Line line : block.getLines())
          for (Text.Element element : line.getElements())
            elements.put(
                new org.json.JSONObject()
                    .put("text", element.getText())
                    .put("bounds", String.valueOf(element.getBoundingBox())));
      String json =
          new org.json.JSONObject()
              .put("cell", index + 1)
              .put("text", text.getText())
              .put("elements", elements)
              .toString();
      try (java.io.FileOutputStream out =
          owner.openFileOutput("ocr-error.json", android.content.Context.MODE_PRIVATE)) {
        out.write(json.getBytes(java.nio.charset.StandardCharsets.UTF_8));
      }
      try (java.io.FileOutputStream out =
          owner.openFileOutput("ocr-error-cell.png", android.content.Context.MODE_PRIVATE)) {
        cell.compress(Bitmap.CompressFormat.PNG, 100, out);
      }
    } catch (Exception ignored) {
      /* Diagnostics must not affect the control loop. */
    }
  }

  private boolean hasInk(Bitmap b, int cell) {
    float cw = b.getWidth() / 4f, ch = b.getHeight() / 4f;
    int col = cell % 4, row = cell / 4;
    int bg = b.getPixel((int) ((col + 0.18) * cw), (int) ((row + 0.18) * ch)),
        contrasting = 0,
        samples = 0;
    for (float y = 0.25f; y < 0.76; y += 0.035f)
      for (float x = 0.15f; x < 0.86; x += 0.035f) {
        int c = b.getPixel((int) ((col + x) * cw), (int) ((row + y) * ch));
        int dr = Color.red(c) - Color.red(bg),
            dg = Color.green(c) - Color.green(bg),
            db = Color.blue(c) - Color.blue(bg);
        if (dr * dr + dg * dg + db * db > 6000) contrasting++;
        samples++;
      }
    return contrasting > Math.max(3, samples / 100);
  }

  @Override
  public void close() {
    clearVisualCache();
    recognizer.close();
  }
}
