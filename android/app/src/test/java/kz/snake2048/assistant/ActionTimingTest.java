package kz.snake2048.assistant;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

public class ActionTimingTest {
  @Test
  public void terminalUndoIsImmediateAtEverySpeed() {
    for (int speed = 0; speed < 4; speed++)
      assertEquals(0, ActionTiming.delayMillis(false, true, "UNDO", speed));
  }

  @Test
  public void ordinaryActionsRetainTheirSelectedPace() {
    long[] delays = {1500, 700, 250, 0};
    for (int speed = 0; speed < 4; speed++) {
      for (String action : new String[] {"LEFT", "RIGHT", "UP", "DOWN", "UNDO"})
        assertEquals(delays[speed], ActionTiming.delayMillis(false, false, action, speed));
      assertEquals(delays[speed], ActionTiming.delayMillis(false, true, "LEFT", speed));
    }
  }

  @Test
  public void stepRemainsImmediate() {
    for (int speed = 0; speed < 4; speed++) {
      assertEquals(0, ActionTiming.delayMillis(true, false, "RIGHT", speed));
      assertEquals(0, ActionTiming.delayMillis(true, false, "UNDO", speed));
    }
  }
}
