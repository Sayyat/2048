package kz.snake2048.assistant;

import static org.junit.Assert.*;

import org.junit.Test;

public class WinWaitTest {
  @Test
  public void delayedOverlayNeverUnlocksMovesAfterTap() {
    WinWait w = new WinWait();
    assertEquals(WinWait.Action.WAIT, w.observeWin(0));
    assertEquals(WinWait.Action.TAP, w.observeWin(600));
    assertEquals(WinWait.Action.WAIT, w.observeWin(1200));
    assertEquals(WinWait.Action.TAP, w.observeWin(3600));
    assertFalse(w.allowBoard(4000, true));
    assertEquals(WinWait.Action.WAIT, w.observeWin(4500));
    assertFalse(w.allowBoard(5000, true));
    assertFalse(w.allowBoard(5600, true));
    assertFalse(w.allowBoard(6200, true));
    assertTrue(w.allowBoard(6800, true));
    assertFalse(w.active());
  }

  @Test
  public void changedBoardRestartsStabilityWindow() {
    WinWait w = new WinWait();
    w.observeWin(0);
    w.observeWin(600);
    assertFalse(w.allowBoard(3000, true));
    assertFalse(w.allowBoard(3600, false));
    assertFalse(w.allowBoard(4200, true));
    assertFalse(w.allowBoard(5000, true));
    assertTrue(w.allowBoard(5800, true));
  }

  @Test
  public void stuckOverlayTimesOutAndStopResetsIt() {
    WinWait w = new WinWait();
    w.observeWin(1000);
    w.observeWin(1600);
    assertEquals(WinWait.Action.TIMEOUT, w.observeWin(61000));
    w.reset();
    assertTrue(w.allowBoard(62000, true));
    assertEquals(WinWait.Action.WAIT, w.observeWin(63000));
  }

  @Test
  public void markerDoesNotConfuseTile2048WithVictory() {
    assertNull(ScreenMarkers.overlay("2 4 1024 2048 65536"));
    assertEquals("WIN", ScreenMarkers.overlay("2048\nYou Win!\nTap to\ncontinue"));
    assertEquals("WIN", ScreenMarkers.overlay("Tap to continue"));
    assertEquals("GAME_OVER", ScreenMarkers.overlay("Game Over!"));
  }
}
