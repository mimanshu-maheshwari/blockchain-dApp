package dev.educational.besu.observer;

import java.net.URI;
import java.time.Duration;
import java.util.Map;

record PluginConfig(
    String observerNode,
    URI collectorUri,
    int queueCapacity,
    int batchSize,
    Duration batchInterval,
    Duration requestTimeout) {

  static PluginConfig fromEnvironment(final Map<String, String> environment) {
    final String observer =
        firstNonBlank(environment.get("BESU_OBSERVER_NODE"), environment.get("SERVICE_NAME"));
    if (observer == null) {
      throw new IllegalArgumentException("BESU_OBSERVER_NODE or SERVICE_NAME must be set");
    }
    if (observer.length() > 128
        || !observer.matches("[A-Za-z0-9._-]+")
        || observer.matches("\\d{1,3}(\\.\\d{1,3}){3}")) {
      throw new IllegalArgumentException(
          "observer node must be a logical service name containing only letters, digits, '.', '_' or '-'");
    }

    final URI collector =
        URI.create(
            environment.getOrDefault(
                "BESU_OBSERVER_COLLECTOR_URL",
                "http://collector:9080/api/v1/observations"));
    if (!("http".equalsIgnoreCase(collector.getScheme())
        || "https".equalsIgnoreCase(collector.getScheme()))) {
      throw new IllegalArgumentException("BESU_OBSERVER_COLLECTOR_URL must use HTTP or HTTPS");
    }
    if (collector.getHost() == null || collector.getUserInfo() != null || collector.getQuery() != null) {
      throw new IllegalArgumentException(
          "collector URL must have a host and must not embed credentials or query parameters");
    }

    return new PluginConfig(
        observer,
        collector,
        positiveInt(environment, "BESU_OBSERVER_QUEUE_CAPACITY", 4096),
        positiveInt(environment, "BESU_OBSERVER_BATCH_SIZE", 100),
        Duration.ofMillis(positiveInt(environment, "BESU_OBSERVER_BATCH_INTERVAL_MS", 500)),
        Duration.ofMillis(positiveInt(environment, "BESU_OBSERVER_REQUEST_TIMEOUT_MS", 3000)));
  }

  private static int positiveInt(
      final Map<String, String> environment, final String name, final int defaultValue) {
    final int value = Integer.parseInt(environment.getOrDefault(name, String.valueOf(defaultValue)));
    if (value <= 0) {
      throw new IllegalArgumentException(name + " must be positive");
    }
    return value;
  }

  private static String firstNonBlank(final String first, final String second) {
    if (first != null && !first.isBlank()) {
      return first;
    }
    return second != null && !second.isBlank() ? second : null;
  }
}
