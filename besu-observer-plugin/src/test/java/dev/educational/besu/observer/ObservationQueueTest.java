package dev.educational.besu.observer;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.time.Instant;
import java.util.UUID;

import org.junit.jupiter.api.Test;

class ObservationQueueTest {
  @Test
  void neverBlocksAndCountsDropsWhenFull() {
    final ObservationQueue queue = new ObservationQueue(1);
    queue.offer(envelope(1));
    queue.offer(envelope(2));
    assertEquals(1, queue.size());
    assertEquals(1, queue.droppedCount());
  }

  private static ObservationEnvelope envelope(final long sequence) {
    return new ObservationEnvelope(
        1,
        "validator1",
        UUID.randomUUID(),
        sequence,
        Instant.now(),
        null,
        "26.7.0",
        "0.1.0",
        new ObservationPayload.ObserverHealth(0, 0));
  }
}
