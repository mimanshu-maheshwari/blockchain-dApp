package dev.educational.besu.observer;

import com.fasterxml.jackson.annotation.JsonSubTypes;
import com.fasterxml.jackson.annotation.JsonTypeInfo;
import java.util.List;

@JsonTypeInfo(use = JsonTypeInfo.Id.NAME, include = JsonTypeInfo.As.PROPERTY, property = "kind")
@JsonSubTypes({
  @JsonSubTypes.Type(value = ObservationPayload.PeerConnected.class, name = "peer_connected"),
  @JsonSubTypes.Type(value = ObservationPayload.PeerDisconnected.class, name = "peer_disconnected"),
  @JsonSubTypes.Type(value = ObservationPayload.PeerMessageReceived.class, name = "peer_message_received"),
  @JsonSubTypes.Type(value = ObservationPayload.BlockAdded.class, name = "block_added"),
  @JsonSubTypes.Type(value = ObservationPayload.BlockReorg.class, name = "block_reorg"),
  @JsonSubTypes.Type(value = ObservationPayload.TransactionAdded.class, name = "transaction_added"),
  @JsonSubTypes.Type(value = ObservationPayload.TransactionDropped.class, name = "transaction_dropped"),
  @JsonSubTypes.Type(value = ObservationPayload.SyncStatus.class, name = "sync_status"),
  @JsonSubTypes.Type(value = ObservationPayload.ObserverHealth.class, name = "observer_health")
})
sealed interface ObservationPayload {
  record Capability(String name, int version) {}

  record PeerConnected(
      String peerId,
      String enode,
      boolean inbound,
      String remoteAddress,
      List<Capability> capabilities)
      implements ObservationPayload {}

  record PeerDisconnected(
      String peerId,
      String enode,
      boolean initiatedByPeer,
      String reasonCode,
      String reason)
      implements ObservationPayload {}

  record PeerMessageReceived(
      String senderPeer,
      String receiverNode,
      Capability capability,
      String messageType,
      int messageCode,
      int payloadSize,
      String payloadHash,
      Long height,
      Long round,
      String decoding)
      implements ObservationPayload {}

  record BlockAdded(
      String blockHash,
      String parentHash,
      long number,
      long timestamp,
      int transactionCount,
      String eventType)
      implements ObservationPayload {}

  record BlockReorg(String blockHash, String parentHash, long number)
      implements ObservationPayload {}

  record TransactionAdded(String transactionHash) implements ObservationPayload {}

  record TransactionDropped(String transactionHash, String reason) implements ObservationPayload {}

  record SyncStatus(boolean syncing, Long currentBlock, Long highestBlock)
      implements ObservationPayload {}

  record ObserverHealth(int queueDepth, long droppedSinceStart) implements ObservationPayload {}
}
