package dev.educational.besu.observer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

import java.util.Map;
import org.junit.jupiter.api.Test;

class PluginConfigTest {
  @Test
  void defaultsToComposeServiceDiscovery() {
    final PluginConfig config = PluginConfig.fromEnvironment(Map.of("SERVICE_NAME", "validator1"));
    assertEquals("validator1", config.observerNode());
    assertEquals("collector", config.collectorUri().getHost());
  }

  @Test
  void rejectsIpLikeDisplayIdentityAndEmbeddedSecrets() {
    assertThrows(
        IllegalArgumentException.class,
        () -> PluginConfig.fromEnvironment(Map.of("SERVICE_NAME", "172.16.239.11")));
    assertThrows(
        IllegalArgumentException.class,
        () ->
            PluginConfig.fromEnvironment(
                Map.of(
                    "SERVICE_NAME",
                    "validator1",
                    "BESU_OBSERVER_COLLECTOR_URL",
                    "http://user:secret@collector:9080/api/v1/observations")));
  }
}
