package dev.educational.besu.observer;

import java.util.List;

import com.fasterxml.jackson.annotation.JsonSubTypes;
import com.fasterxml.jackson.annotation.JsonTypeInfo;

@JsonTypeInfo(use = JsonTypeInfo.Id.NAME, include = JsonTypeInfo.As.PROPERTY, property = "kind")
@JsonSubTypes({
    @JsonSubTypes.Type(value = ObservationPayload.PeerConnected.class, name = "peer_connected"),
    @JsonSubTypes.Type(value = ObservationPayload.PeerDisconnected.class, name = "peer_disconnected"),
    @JsonSubTypes.Type(value = ObservationPayload.PeerMessageReceived.class, name = "peer_message_received"),
    @JsonSubTypes.Type(value = ObservationPayload.EthMessageReceived.class, name = "eth_message_received"),
    @JsonSubTypes.Type(value = ObservationPayload.BlockAdded.class, name = "block_added"),
    @JsonSubTypes.Type(value = ObservationPayload.BlockAccepted.class, name = "block_accepted"),
    @JsonSubTypes.Type(value = ObservationPayload.BlockMessageReceived.class, name = "block_message_received"),
    @JsonSubTypes.Type(value = ObservationPayload.BlockReorg.class, name = "block_reorg"),
    @JsonSubTypes.Type(value = ObservationPayload.BlockPropagated.class, name = "block_propagated"),
    @JsonSubTypes.Type(value = ObservationPayload.TransactionAdded.class, name = "transaction_added"),
    @JsonSubTypes.Type(value = ObservationPayload.TransactionMessageReceived.class, name = "transaction_message_received"),
    @JsonSubTypes.Type(value = ObservationPayload.TransactionDropped.class, name = "transaction_dropped"),
    @JsonSubTypes.Type(value = ObservationPayload.SyncStatus.class, name = "sync_status"),
    @JsonSubTypes.Type(value = ObservationPayload.InitialSyncCompleted.class, name = "initial_sync_completed"),
    @JsonSubTypes.Type(value = ObservationPayload.InitialSyncRestarted.class, name = "initial_sync_restarted"),
    @JsonSubTypes.Type(value = ObservationPayload.BadBlock.class, name = "bad_block"),
    @JsonSubTypes.Type(value = ObservationPayload.ContractLog.class, name = "contract_log"),
    @JsonSubTypes.Type(value = ObservationPayload.ObserverHealth.class, name = "observer_health")
})
sealed interface ObservationPayload {
  record Capability(String name, int version) {
  }

  record PeerConnected(
      String peerId,
      String enode,
      boolean inbound,
      String remoteAddress,
      List<Capability> capabilities)
      implements ObservationPayload {
  }

  record PeerDisconnected(
      String peerId,
      String enode,
      boolean initiatedByPeer,
      String reasonCode,
      String reason)
      implements ObservationPayload {
  }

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
      implements ObservationPayload {
  }

  record EthMessageReceived(
      String senderPeer,
      String receiverNode,
      Capability capability,
      String messageType,
      int messageCode,
      int payloadSize,
      String payloadHash,
      String artifactHash,
      String decoding)
      implements ObservationPayload {
  }

  record BlockAdded(
      String blockHash,
      String parentHash,
      long number,
      long timestamp,
      int transactionCount,
      String eventType)
      implements ObservationPayload {
  }

  record BlockAccepted(
      String blockHash,
      String parentHash,
      long number,
      long timestamp,
      int transactionCount,
      String eventType)
      implements ObservationPayload {
  }

  record BlockMessageReceived(
      String senderPeer, String receiverNode, Capability capability, String messageType,
      int messageCode, int payloadSize, String payloadHash, String blockHash, String decoding)
      implements ObservationPayload {
  }

  record BlockReorg(String blockHash, String parentHash, long number)
      implements ObservationPayload {
  }

  record TransactionAdded(String transactionHash) implements ObservationPayload {
  }

  record BlockPropagated(String blockHash, String parentHash, long number) implements ObservationPayload {
  }

  record TransactionMessageReceived(
      String senderPeer,
      String receiverNode,
      Capability capability,
      String messageType,
      int messageCode,
      int payloadSize,
      String payloadHash,
      List<String> transactionHashes,
      String decoding)
      implements ObservationPayload {
  }

  record TransactionDropped(String transactionHash, String reason) implements ObservationPayload {
  }

  record SyncStatus(boolean syncing, Long currentBlock, Long highestBlock)
      implements ObservationPayload {
  }

  record ObserverHealth(int queueDepth, long droppedSinceStart) implements ObservationPayload {
  }

  record InitialSyncCompleted() implements ObservationPayload {
  }

  record InitialSyncRestarted() implements ObservationPayload {
  }

  record BadBlock(
      String blockHash,
      String parentHash,
      long number,
      String cause)
      implements ObservationPayload {
  }

  record ContractLog(
      String address,
      String data,
      List<String> topics,
      String blockHash,
      long blockNumber,
      String transactionHash,
      long transactionIndex,
      long logIndex,
      boolean removed)
      implements ObservationPayload {
  }
}
