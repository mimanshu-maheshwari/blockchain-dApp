package dev.educational.besu.observer;

import java.io.IOException;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Supplier;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;

final class BatchSender implements Runnable {
  private static final Logger LOG = LoggerFactory.getLogger(BatchSender.class);
  private static final long HEALTH_INTERVAL_MILLIS = 5_000;

  private final PluginConfig config;
  private final ObservationQueue queue;
  private final AtomicBoolean running;
  private final Supplier<ObservationEnvelope> healthObservation;
  private final ObjectMapper mapper = objectMapper();
  private final HttpClient client = HttpClient.newBuilder().connectTimeout(java.time.Duration.ofSeconds(3)).build();

  BatchSender(
      final PluginConfig config,
      final ObservationQueue queue,
      final AtomicBoolean running,
      final Supplier<ObservationEnvelope> healthObservation) {
    this.config = config;
    this.queue = queue;
    this.running = running;
    this.healthObservation = healthObservation;
  }

  @Override
  public void run() {
    long nextHealthAt = System.currentTimeMillis() + HEALTH_INTERVAL_MILLIS;
    while (running.get() || queue.size() > 0) {
      try {
        final List<ObservationEnvelope> batch = new ArrayList<>(config.batchSize());
        final ObservationEnvelope first = queue.poll(config.batchInterval().toMillis());
        if (first != null) {
          batch.add(first);
          queue.drainTo(batch, config.batchSize() - 1);
        }
        if (System.currentTimeMillis() >= nextHealthAt && batch.size() < config.batchSize()) {
          batch.add(healthObservation.get());
          nextHealthAt = System.currentTimeMillis() + HEALTH_INTERVAL_MILLIS;
        }
        if (!batch.isEmpty()) {
          try {
            send(batch);
          } catch (PermanentDeliveryException invalidBatch) {
            LOG.error("Dropping permanently rejected observation batch", invalidBatch);
          } catch (IOException deliveryFailure) {
            batch.forEach(queue::offer);
            LOG.warn("Failed to deliver Besu observations; events were returned to the bounded queue", deliveryFailure);
            Thread.sleep(Math.min(1_000, config.batchInterval().toMillis()));
          }
        }
      } catch (InterruptedException interrupted) {
        Thread.currentThread().interrupt();
        break;
      } catch (RuntimeException error) {
        LOG.warn("Unexpected observer delivery failure", error);
      }
    }
  }

  static ObjectMapper objectMapper() {
    return new ObjectMapper()
        .registerModule(new JavaTimeModule())
        .setPropertyNamingStrategy(PropertyNamingStrategies.SNAKE_CASE)
        .disable(SerializationFeature.WRITE_DATES_AS_TIMESTAMPS);
  }

  private void send(final List<ObservationEnvelope> batch) throws IOException, InterruptedException {
    final byte[] body = mapper.writeValueAsBytes(new ObservationBatch(batch));
    LOG.info("Request JSON: {}", new String(body, java.nio.charset.StandardCharsets.UTF_8));
    final HttpRequest request = HttpRequest.newBuilder(config.collectorUri())
        .timeout(config.requestTimeout())
        .header("Content-Type", "application/json")
        .POST(HttpRequest.BodyPublishers.ofByteArray(body))
        .build();
    final HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString());
    if (response.statusCode() == 422) {
      throw new PermanentDeliveryException("collector rejected observation batch: " + response.body());
    }
    if (response.statusCode() < 200 || response.statusCode() >= 300) {
      LOG.error("Collector response: status={}, body={}", response.statusCode(), response.body());
      throw new IOException(
          "collector returned HTTP " + response.statusCode() + ": " + response.body() + " at " + Instant.now());
    }
  }
}
