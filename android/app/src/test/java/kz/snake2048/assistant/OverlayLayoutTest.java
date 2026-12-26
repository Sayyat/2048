package kz.snake2048.assistant;

import static org.junit.Assert.*;

import org.junit.Test;

public class OverlayLayoutTest {
  @Test
  public void portraitUsesBothGapsAndLeavesScoreUndoAndBoardOpen() {
    OverlayLayout layout =
        OverlayLayout.place(1080, 2400, 0, 107, 0, 60, 80, 821, 1011, 1782, 788, 728, 2.55f);
    assertTrue(layout.upper.height >= 320);
    assertTrue(layout.upper.top >= 107);
    assertTrue(layout.upper.top + layout.upper.height < 499); // actual score header
    assertTrue(layout.lower.top > 1782);
    assertTrue(layout.lower.height >= 440);
    assertTrue(layout.lower.top + layout.lower.height <= 2340);
    assertEquals(layout.upper.left, layout.lower.left);
    assertEquals(layout.upper.width, layout.lower.width);
  }

  @Test
  public void undoBelowBoardIsLeftAccessible() {
    OverlayLayout layout =
        OverlayLayout.place(1080, 2400, 0, 107, 0, 60, 0, 745, 1080, 1825, 540, 1887, 2.55f);
    assertTrue(layout.lower.top > 1887 + 70);
    assertTrue(layout.lower.height >= 200);
    assertTrue(layout.lower.left >= 0);
    assertTrue(layout.lower.left + layout.lower.width <= 1080);
  }

  @Test
  public void differentDensitiesAndInsetsKeepDocksOutsideBoard() {
    for (int width : new int[] {720, 1080, 1440}) {
      int height = width * 20 / 9;
      float density = width / 420f;
      int boardTop = height / 2 - width / 2;
      int boardBottom = boardTop + width;
      OverlayLayout layout =
          OverlayLayout.place(
              width,
              height,
              12,
              50,
              12,
              80,
              20,
              boardTop,
              width - 20,
              boardBottom,
              -1,
              -1,
              density);
      assertTrue(layout.upper.top >= 50);
      assertTrue(layout.upper.top + layout.upper.height <= boardTop);
      assertTrue(layout.lower.top >= boardBottom);
      assertTrue(layout.lower.top + layout.lower.height <= height - 80);
    }
  }
}
