package kz.snake2048.assistant;

import java.util.ArrayDeque;
import java.util.Arrays;

/** Exact visual identities learned only from boards verified by the native controller. */
final class TileVisualCache {
  private static final class Sample {
    final int tile, hash;
    final int[] pixels;
    int confirmations = 1;
    long lastFrame;

    Sample(int tile, int[] pixels, long frame) {
      this.tile = tile;
      this.pixels = pixels.clone();
      hash = Arrays.hashCode(pixels);
      lastFrame = frame;
    }
  }

  private final int budgetBytes;
  private int bytes;
  private long frame;
  private final ArrayDeque<Sample> recent = new ArrayDeque<>();

  TileVisualCache(int budgetBytes) {
    this.budgetBytes = Math.max(0, budgetBytes);
  }

  void clear() {
    recent.clear();
    bytes = 0;
  }

  int bytes() {
    return bytes;
  }

  int size() {
    return recent.size();
  }

  private Sample find(int[] pixels) {
    int hash = Arrays.hashCode(pixels);
    for (Sample sample : recent)
      if (sample.hash == hash && Arrays.equals(sample.pixels, pixels)) return sample;
    return null;
  }

  int[] recognize(int[][] pixels) {
    int[] tiles = recognizeCells(pixels);
    if (tiles == null) return null;
    for (int tile : tiles) if (tile < 0) return null;
    return tiles;
  }

  int[] recognizeCells(int[][] pixels) {
    if (pixels == null || pixels.length != 16) return null;
    int[] tiles = new int[16];
    Arrays.fill(tiles, -1);
    for (int i = 0; i < 16; i++) {
      if (pixels[i] == null || pixels[i].length == 0) return null;
      Sample sample = find(pixels[i]);
      if (sample != null && sample.confirmations >= 2) {
        tiles[i] = sample.tile;
        recent.remove(sample);
        recent.addLast(sample);
      }
    }
    return tiles;
  }

  void remember(int[] tiles, int[][] pixels) {
    if (tiles == null || tiles.length != 16 || pixels == null || pixels.length != 16)
      throw new IllegalArgumentException("Incomplete board");
    for (int i = 0; i < 16; i++) {
      int tile = tiles[i];
      if (tile < 0
          || tile == 1
          || (tile & (tile - 1)) != 0
          || pixels[i] == null
          || pixels[i].length == 0) throw new IllegalArgumentException("Invalid tile observation");
      Sample previous = find(pixels[i]);
      if (previous != null && previous.tile != tile) {
        // Conflicting labels cannot become a visual identity.
        clear();
        return;
      }
    }
    long observation = ++frame;
    for (int i = 0; i < 16; i++) {
      Sample sample = find(pixels[i]);
      if (sample != null) {
        if (sample.tile != tiles[i]) {
          clear();
          return;
        }
        if (sample.lastFrame != observation) {
          sample.confirmations = Math.min(2, sample.confirmations + 1);
          sample.lastFrame = observation;
        }
        recent.remove(sample);
        recent.addLast(sample);
        continue;
      }
      long cost = (long) pixels[i].length * Integer.BYTES;
      if (cost > budgetBytes) continue;
      while (bytes + cost > budgetBytes && !recent.isEmpty()) {
        Sample oldest = recent.removeFirst();
        bytes -= oldest.pixels.length * Integer.BYTES;
      }
      sample = new Sample(tiles[i], pixels[i], observation);
      recent.addLast(sample);
      bytes += (int) cost;
    }
  }
}
