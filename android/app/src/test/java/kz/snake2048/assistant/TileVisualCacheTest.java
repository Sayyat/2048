package kz.snake2048.assistant;

import static org.junit.Assert.*;

import org.junit.Test;

public class TileVisualCacheTest {
  private int[][] frame(int variant) {
    int[][] pixels = new int[16][];
    for (int i = 0; i < 16; i++) pixels[i] = new int[] {i, variant, 255};
    return pixels;
  }

  private int[] tiles() {
    int[] values = new int[16];
    for (int i = 0; i < 16; i++) values[i] = i % 3 == 0 ? 0 : 1 << (i % 10 + 1);
    return values;
  }

  @Test
  public void partialRecognitionKeepsUnknownCellsExplicit() {
    TileVisualCache cache = new TileVisualCache(4096);
    cache.remember(tiles(), frame(1));
    cache.remember(tiles(), frame(1));
    int[][] changed = frame(1);
    changed[7][1]++;
    int[] known = cache.recognizeCells(changed);
    assertEquals(-1, known[7]);
    for (int i = 0; i < 16; i++) if (i != 7) assertEquals(tiles()[i], known[i]);
    assertNull(cache.recognize(changed));
  }

  @Test
  public void neverGuessesUnknownOrPartiallyKnownFrames() {
    TileVisualCache cache = new TileVisualCache(4096);
    int[][] frame = frame(1);
    assertNull(cache.recognize(frame));
    cache.remember(tiles(), frame);
    assertNull(cache.recognize(frame)); // one verified observation is not enough
    cache.remember(tiles(), frame);
    assertArrayEquals(tiles(), cache.recognize(frame));
    frame[9][1]++;
    assertNull(cache.recognize(frame));
  }

  @Test
  public void hashCollisionStillRequiresEveryPixelToMatch() {
    TileVisualCache cache = new TileVisualCache(4096);
    int[][] frame = frame(1);
    frame[0] = new int[] {0, 31};
    cache.remember(tiles(), frame);
    cache.remember(tiles(), frame);
    frame[0] = new int[] {1, 0};
    assertEquals(java.util.Arrays.hashCode(new int[] {0, 31}), java.util.Arrays.hashCode(frame[0]));
    assertNull(cache.recognize(frame));
  }

  @Test
  public void movedSpritesKeepTheirIdentityButChangedPixelsDoNot() {
    TileVisualCache cache = new TileVisualCache(4096);
    int[][] frame = frame(1);
    cache.remember(tiles(), frame);
    cache.remember(tiles(), frame);
    int[] first = frame[0];
    frame[0] = frame[1];
    frame[1] = first;
    int[] moved = tiles();
    int value = moved[0];
    moved[0] = moved[1];
    moved[1] = value;
    assertArrayEquals(moved, cache.recognize(frame));
    assertArrayEquals(tiles(), cache.recognize(frame(1)));
    assertNull(cache.recognize(frame(2))); // changed color/overlay pixels
  }

  @Test
  public void duplicateSpritesWithinOneFrameAreOnlyOneConfirmation() {
    TileVisualCache cache = new TileVisualCache(4096);
    int[][] pixels = frame(1);
    int[] values = new int[16];
    java.util.Arrays.fill(values, 2);
    for (int i = 0; i < 16; i++) pixels[i] = new int[] {10, 10, 0xff123456};
    cache.remember(values, pixels);
    assertNull(cache.recognize(pixels));
    cache.remember(values, pixels);
    assertArrayEquals(values, cache.recognize(pixels));
    assertEquals(1, cache.size());
  }

  @Test
  public void conflictingLabelsInvalidateTheCache() {
    TileVisualCache cache = new TileVisualCache(4096);
    cache.remember(tiles(), frame(1));
    int[] changed = tiles();
    changed[4] = 2;
    cache.remember(changed, frame(1));
    assertEquals(0, cache.size());
    assertNull(cache.recognize(frame(1)));
  }

  @Test
  public void memoryIsBoundedAndClearDropsAllIdentities() {
    TileVisualCache cache = new TileVisualCache(16 * 3 * 4);
    cache.remember(tiles(), frame(1));
    cache.remember(tiles(), frame(1));
    assertArrayEquals(tiles(), cache.recognize(frame(1)));
    cache.remember(tiles(), frame(2));
    cache.remember(tiles(), frame(2));
    assertTrue(cache.bytes() <= 16 * 3 * 4);
    assertNull(cache.recognize(frame(1)));
    assertArrayEquals(tiles(), cache.recognize(frame(2)));
    cache.clear();
    assertEquals(0, cache.bytes());
    assertNull(cache.recognize(frame(2)));
  }

  @Test
  public void invalidObservationsAreNotLearned() {
    TileVisualCache cache = new TileVisualCache(4096);
    int[] bad = tiles();
    bad[2] = 3;
    try {
      cache.remember(bad, frame(1));
      fail("Invalid tile accepted");
    } catch (IllegalArgumentException expected) {
      assertEquals(0, cache.size());
    }
    assertNull(cache.recognize(frame(1)));
  }
}
