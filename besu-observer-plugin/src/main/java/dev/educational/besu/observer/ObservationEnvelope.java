package dev.educational.besu.observer;

import java.time.Instant;
import java.util.UUID;

import com.fasterxml.jackson.annotation.JsonInclude;

@JsonInclude(JsonInclude.Include.NON_NULL)
record ObservationEnvelope(
    int schemaVersion,
    String observerNode,
    UUID pluginBootId,
    long sequence,
    Instant observedAt,
    Instant collectorReceivedAt,
    String besuVersion,
    String pluginVersion,
    ObservationPayload observation) {
}
