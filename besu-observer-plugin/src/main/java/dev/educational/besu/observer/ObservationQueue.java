package dev.educational.besu.observer;

import java.util.List;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.LongAdder;

final class ObservationQueue {
  private final ArrayBlockingQueue<ObservationEnvelope> queue;
  private final LongAdder dropped = new LongAdder();

  ObservationQueue(final int capacity) {
    queue = new ArrayBlockingQueue<>(capacity);
  }

  void offer(final ObservationEnvelope observation) {
    if (!queue.offer(observation)) {
      dropped.increment();
    }
  }

  ObservationEnvelope poll(final long timeoutMillis) throws InterruptedException {
    return queue.poll(timeoutMillis, TimeUnit.MILLISECONDS);
  }

  void drainTo(final List<ObservationEnvelope> target, final int limit) {
    queue.drainTo(target, limit);
  }

  int size() {
    return queue.size();
  }

  long droppedCount() {
    return dropped.sum();
  }
}

