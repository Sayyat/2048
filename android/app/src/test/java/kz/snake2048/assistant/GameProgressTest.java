package kz.snake2048.assistant;

import static org.junit.Assert.*;

import org.junit.Test;

public class GameProgressTest {
  @Test
  public void pauseResumeAndUndoKeepFirstArrival() {
    GameProgress clock = new GameProgress();
    int[] before = new int[16];
    before[12] = 1024;
    clock.attach(before, 1000);
    int[] merged = before.clone();
    merged[12] = 2048;
    clock.observe(merged, 126000);
    clock.stop(127000);
    assertEquals(Long.valueOf(125000), clock.milestones.get(2048));
    assertEquals(126000, clock.elapsed(500000));
    clock.start(500000);
    clock.observe(before, 501000);
    clock.observe(merged, 502000);
    assertEquals(Long.valueOf(125000), clock.milestones.get(2048));
    assertEquals("02:05", GameProgress.display(clock.milestones.get(2048)));
  }

  @Test
  public void oldGameHasUnknownPastAndFreshGameResets() {
    GameProgress clock = new GameProgress();
    int[] old = new int[16];
    old[12] = 65536;
    clock.attach(old, 500);
    clock.observe(old, 1000);
    assertTrue(clock.milestones.isEmpty());
    assertTrue(clock.milestoneText().contains("--:--"));
    int[] higher = old.clone();
    higher[12] = 131072;
    clock.observe(higher, 1500);
    assertEquals(Long.valueOf(1000), clock.milestones.get(131072));
    clock.stop(2000);
    int[] fresh = new int[16];
    fresh[0] = fresh[15] = 2;
    clock.attach(fresh, 6000);
    assertEquals(0, clock.elapsed(6000));
    assertEquals(2, clock.highestSeen);
    assertTrue(clock.milestones.isEmpty());
  }

  @Test
  public void finishRequiresAllSixteenTilesAndSurvivesUndo() {
    int[] ideal = {
      4, 8, 16, 32, 512, 256, 128, 64, 1024, 2048, 4096, 8192, 131072, 65536, 32768, 16384
    };
    int[] incomplete = ideal.clone();
    incomplete[7] = 16;
    GameProgress clock = new GameProgress();
    clock.attach(incomplete, 0);
    clock.observe(incomplete, 1000);
    assertNull(clock.snakeFinishedMs);
    clock.observe(ideal, 2000);
    clock.observe(incomplete, 3000);
    clock.observe(ideal, 4000);
    assertEquals(Long.valueOf(2000), clock.snakeFinishedMs);
    clock.reset(ideal);
    clock.start(5000);
    clock.observe(ideal, 6000);
    assertNull("Existing complete board has no known historical time", clock.snakeFinishedMs);
  }

  @Test
  public void delayedSolverUsesObservationTimeAndPausedFramesDoNotRecord() {
    GameProgress clock = new GameProgress();
    clock.attach(new int[16], 0);
    int[] board = new int[16];
    board[12] = 2048;
    clock.observe(board, 1000);
    assertEquals(Long.valueOf(1000), clock.milestones.get(2048));
    clock.stop(1000);
    assertEquals(1000, clock.elapsed(30000));
    board[12] = 4096;
    clock.observe(board, 31000);
    assertNull(clock.milestones.get(4096));
    assertEquals("1:00:01", GameProgress.display(3601000L));
  }

  @Test
  public void manualMovesWhilePausedDoNotInventArrivalTimes() {
    GameProgress clock = new GameProgress();
    int[] board = new int[16];
    board[12] = 1024;
    clock.attach(board, 100);
    clock.stop(200);
    board[12] = 2048;
    clock.start(5000);
    clock.attach(board, 5000);
    clock.observe(board, 5100);
    assertFalse(clock.milestones.containsKey(2048));
    assertEquals(200, clock.elapsed(5100));
  }
}
