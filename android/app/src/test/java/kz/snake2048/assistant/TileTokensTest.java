package kz.snake2048.assistant;

import static org.junit.Assert.*;

import java.util.*;
import org.junit.Test;

public class TileTokensTest {
  @Test
  public void containedPhoneSixIsPartOfSixtyFourInEitherOrder() {
    TileTokens.Token full = new TileTokens.Token("64", 58, 75, 154, 135);
    TileTokens.Token part = new TileTokens.Token("6", 58, 74, 95, 135);
    assertEquals("64", TileTokens.digits(Arrays.asList(full, part)));
    assertEquals("64", TileTokens.digits(Arrays.asList(part, full)));
  }

  @Test(expected = IllegalArgumentException.class)
  public void matchingFragmentAtWrongPositionIsRejected() {
    TileTokens.digits(
        Arrays.asList(
            new TileTokens.Token("64", 58, 75, 154, 135),
            new TileTokens.Token("6", 111, 75, 154, 135)));
  }

  @Test(expected = IllegalArgumentException.class)
  public void conflictingContainedFragmentIsRejected() {
    TileTokens.digits(
        Arrays.asList(
            new TileTokens.Token("64", 58, 75, 154, 135),
            new TileTokens.Token("8", 58, 75, 95, 135)));
  }

  @Test
  public void phoneDuplicateTwoIsOneDetection() {
    assertEquals(
        "2",
        TileTokens.digits(
            Arrays.asList(
                new TileTokens.Token("2", 91, 78, 119, 139),
                new TileTokens.Token("2", 94, 80, 137, 139))));
  }

  @Test
  public void adjacentTwosAreNotSilentlyCollapsed() {
    assertEquals(
        "22",
        TileTokens.digits(
            Arrays.asList(
                new TileTokens.Token("2", 10, 20, 30, 70),
                new TileTokens.Token("2", 40, 20, 60, 70))));
  }

  @Test
  public void splitDigitsAreOrdered() {
    assertEquals(
        "16",
        TileTokens.digits(
            Arrays.asList(
                new TileTokens.Token("6", 40, 20, 60, 70),
                new TileTokens.Token("1", 10, 20, 30, 70))));
    assertEquals("", TileTokens.digits(Collections.emptyList()));
  }

  @Test(expected = IllegalArgumentException.class)
  public void conflictingOverlappingNumbersRemainUncertain() {
    TileTokens.digits(
        Arrays.asList(
            new TileTokens.Token("2", 10, 20, 30, 70), new TileTokens.Token("4", 11, 21, 31, 71)));
  }
}
