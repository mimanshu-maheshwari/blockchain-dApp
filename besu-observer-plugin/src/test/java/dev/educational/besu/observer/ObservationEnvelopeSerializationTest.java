package dev.educational.besu.observer;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.List;
import java.util.UUID;

import org.junit.jupiter.api.Test;

import com.fasterxml.jackson.databind.JsonNode;

class ObservationEnvelopeSerializationTest {
  private static final UUID BOOT_ID = UUID.fromString("00000000-0000-0000-0000-000000000001");
  private static final Instant OBSERVED_AT = Instant.parse("2026-08-04T08:00:00Z");

  /**
   * The fixture is shared with the Rust collector, which asserts the same file parses and is
   * accepted. Both sides therefore fail if either drifts from the wire contract.
   */
  @Test
  void allTypedPayloadsMatchTheSharedContract() throws Exception {
    final List<ObservationEnvelope> observations = List.of(
        envelope(
            1,
            new ObservationPayload.PeerConnected(
                "0xpeer1",
                "enode://peer1@validator2:30303",
                true,
                "validator2/172.16.239.12:30303",
                List.of(new ObservationPayload.Capability("istanbul", 100)))),
        envelope(
            2,
            new ObservationPayload.PeerDisconnected(
                "0xpeer1",
                "enode://peer1@validator2:30303",
                false,
                "0x00",
                "requested")),
        envelope(
            3,
            new ObservationPayload.PeerMessageReceived(
                "0xpeer1",
                "validator1",
                new ObservationPayload.Capability("istanbul", 100),
                "prepare",
                19,
                128,
                "0xpayload",
                null,
                null,
                "raw_only")),
        envelope(
            4,
            new ObservationPayload.BlockAdded(
                "0xblock2", "0xblock1", 2, 1_785_830_400L, 1, "head_advanced")),
        envelope(5, new ObservationPayload.BlockReorg("0xblock2b", "0xblock1", 2)),
        envelope(6, new ObservationPayload.TransactionAdded("0xtx1")),
        envelope(7, new ObservationPayload.TransactionDropped("0xtx2", "replaced")),
        envelope(8, new ObservationPayload.SyncStatus(true, 10L, 12L)),
        envelope(9, new ObservationPayload.ObserverHealth(3, 2)));

    final JsonNode actual = BatchSender.objectMapper().valueToTree(new ObservationBatch(observations));
    final Path fixture = Path.of("..", "collector", "contract-fixtures", "plugin-observations-v2.json");
    final JsonNode expected = BatchSender.objectMapper().readTree(Files.readString(fixture));
    // JSON has one integral number type; Jackson's tree equality nevertheless
    // distinguishes
    // IntNode from LongNode. Compare canonical JSON so the shared wire contract
    // validates names,
    // values, nullability, nesting, and ordering without treating Java integer
    // width as protocol.
    assertEquals(expected.toString(), actual.toString());
  }

  private static ObservationEnvelope envelope(
      final long sequence, final ObservationPayload payload) {
    // Versions and schema come from the build rather than literals, so a bump in
    // besu-net.toml surfaces here as a fixture mismatch instead of passing
    // silently against stale expectations.
    return new ObservationEnvelope(
        BesuObserverPlugin.SCHEMA_VERSION,
        "validator1",
        BOOT_ID,
        sequence,
        OBSERVED_AT,
        null,
        BuildInfo.besuVersion(),
        BuildInfo.pluginVersion(),
        payload);
  }
}
