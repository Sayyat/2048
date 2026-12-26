package kz.snake2048.assistant;

import static org.junit.Assert.*;

import org.junit.Test;

public class FrameStabilityTest {
  @Test
  public void aFrameBeforeTheGestureCannotPassTheGate() {
    FrameStability gate = new FrameStability(100);
    gate.observe(new int[] {2, 4}, 99, 100);
    assertFalse(gate.stable(1_000_000_000L));
  }

  @Test
  public void aFreshFrameMustRemainQuietBeforeReading() {
    FrameStability gate = new FrameStability(100);
    gate.observe(new int[] {2, 4}, 100, 200);
    assertFalse(gate.stable(100 + FrameStability.QUIET_NANOS - 1));
    assertTrue(gate.stable(100 + FrameStability.QUIET_NANOS));
  }

  @Test
  public void animationResetsTheQuietInterval() {
    FrameStability gate = new FrameStability(0);
    gate.observe(new int[] {2, 4}, 10, 10);
    gate.observe(new int[] {4, 2}, 20_000_000, 20_000_000);
    assertFalse(gate.stable(40_000_000));
    assertTrue(gate.stable(20_000_000 + FrameStability.QUIET_NANOS));
  }

  @Test
  public void identicalNewFramesDoNotExtendTheWait() {
    FrameStability gate = new FrameStability(0);
    gate.observe(new int[] {2, 4}, 10, 10);
    gate.observe(new int[] {2, 4}, 20_000_000, 20_000_000);
    assertTrue(gate.stable(10 + FrameStability.QUIET_NANOS));
  }

  @Test
  public void hashCollisionsCannotHideAnAnimationChange() {
    FrameStability gate = new FrameStability(0);
    gate.observe(new int[] {0, 31}, 10, 10);
    gate.observe(new int[] {1, 0}, 20_000_000, 20_000_000);
    assertFalse(gate.stable(40_000_000));
  }

  @Test
  public void quietTimeCanFinishWhenTheDisplayStopsProducingIdenticalFrames() {
    FrameStability gate = new FrameStability(10);
    gate.observe(new int[] {2, 4}, 10, 20);
    assertEquals(FrameStability.QUIET_NANOS - 10, gate.remainingNanos(20));
    assertEquals(0, gate.remainingNanos(20 + FrameStability.QUIET_NANOS));
    assertTrue(gate.stable(20 + FrameStability.QUIET_NANOS));
  }

  @Test
  public void anAlreadyQuietFreshFrameDoesNotAddAnotherFixedDelay() {
    FrameStability gate = new FrameStability(10);
    gate.observe(new int[] {2, 4}, 10, 50_000_000);
    assertArrayEquals(new int[] {2, 4}, gate.stablePixels(50_000_000));
  }
}
