package dev.educational.besu.observer;

import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.time.Instant;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;

import org.hyperledger.besu.datatypes.Transaction;
import org.hyperledger.besu.plugin.BesuPlugin;
import org.hyperledger.besu.plugin.ServiceManager;
import org.hyperledger.besu.plugin.data.AddedBlockContext;
import org.hyperledger.besu.plugin.data.BadBlockCause;
import org.hyperledger.besu.plugin.data.BlockHeader;
import org.hyperledger.besu.plugin.data.LogWithMetadata;
import org.hyperledger.besu.plugin.data.PropagatedBlockContext;
import org.hyperledger.besu.plugin.data.SyncStatus;
import org.hyperledger.besu.plugin.data.p2p.Capability;
import org.hyperledger.besu.plugin.data.p2p.PeerConnection;
import org.hyperledger.besu.plugin.services.BesuEvents;
import org.hyperledger.besu.plugin.services.p2p.P2PService;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class BesuObserverPlugin implements BesuPlugin, BesuEvents.TransactionAddedListener,
    BesuEvents.BlockAddedListener, BesuEvents.BlockPropagatedListener, BesuEvents.InitialSyncCompletionListener,
    BesuEvents.TransactionDroppedListener, BesuEvents.SyncStatusListener, BesuEvents.BlockReorgListener,
    BesuEvents.LogListener, BesuEvents.BadBlockListener, BesuEvents.TTDReachedListener, P2PService.ConnectionListener,
    P2PService.DisconnectionListener {
  private static final Logger LOG = LoggerFactory.getLogger(BesuObserverPlugin.class);
  private static final String PLUGIN_NAME = "educational-besu-observer";
  private static final int SCHEMA_VERSION = 1;
  private static final String TARGET_BESU_VERSION = "26.7.0";
  private static final String PLUGIN_VERSION = "0.1.0";
  private static final SimpleCapability QBFT_CAPABILITY = new SimpleCapability("istanbul", 100);
  // Besu deployments negotiate different eth protocol revisions. Besu 26.7
  // commonly negotiates eth/71, while older peers may use 66-70. Subscribe to
  // every revision supported by this release; events carry the negotiated
  // capability so consumers can report exact provenance.
  private static final List<SimpleCapability> ETH_CAPABILITIES = java.util.stream.IntStream.rangeClosed(66, 71)
      .mapToObj(version -> new SimpleCapability("eth", version))
      .toList();

  private final UUID bootId = UUID.randomUUID();
  private final AtomicLong sequence = new AtomicLong();
  private final AtomicBoolean running = new AtomicBoolean();
  private final List<ListenerRegistration> eventListeners = new ArrayList<>();
  private ServiceManager services;
  private PluginConfig config;
  private ObservationQueue queue;
  private Thread senderThread;

  @Override
  public String getName() {
    return PLUGIN_NAME;
  }

  @Override
  public void register(final ServiceManager context) {
    services = context;
    config = PluginConfig.fromEnvironment(System.getenv());
    queue = new ObservationQueue(config.queueCapacity());
  }

  @Override
  public void start() {
    final BesuEvents events = services
        .getService(BesuEvents.class)
        .orElseThrow(() -> new IllegalStateException("BesuEvents service unavailable"));
    final P2PService p2p = services
        .getService(P2PService.class)
        .orElseThrow(() -> new IllegalStateException("P2PService unavailable"));

    running.set(true);
    senderThread = Thread.ofPlatform()
        .name("besu-observer-sender")
        .daemon(true)
        .start(new BatchSender(config, queue, running, this::healthObservation));

    eventListeners.add(
        new ListenerRegistration(
            events.addBlockAddedListener(this::onBlockAdded), events::removeBlockAddedListener));
    eventListeners.add(
        new ListenerRegistration(
            events.addBlockReorgListener(this::onBlockReorg), events::removeBlockReorgListener));
    eventListeners.add(
        new ListenerRegistration(
            events.addTransactionAddedListener(this::onTransactionAdded),
            events::removeTransactionAddedListener));
    eventListeners.add(
        new ListenerRegistration(
            events.addTransactionDroppedListener(this::onTransactionDropped),
            events::removeTransactionDroppedListener));
    eventListeners.add(
        new ListenerRegistration(
            events.addSyncStatusListener(this::onSyncStatusChanged), events::removeSyncStatusListener));
    eventListeners.add(
        new ListenerRegistration(
            events.addBlockPropagatedListener(this::onBlockPropagated),
            events::removeBlockPropagatedListener));

    // These public API subscriptions currently have no unsubscribe counterpart.
    // Callbacks are
    // therefore guarded by `running` and become no-ops after stop().
    p2p.subscribeConnect(this::onConnect);
    p2p.subscribeDisconnect(this::onDisconnect);
    p2p.subscribeMessage(QBFT_CAPABILITY, this::onQbftMessage);
    ETH_CAPABILITIES.forEach(capability -> p2p.subscribeMessage(capability, this::onEthMessage));
    LOG.info(
        "Started Besu observer for {} targeting plugin API {} and collector {}",
        config.observerNode(),
        TARGET_BESU_VERSION,
        config.collectorUri());
  }

  @Override
  public void stop() {
    running.set(false);
    eventListeners.forEach(ListenerRegistration::remove);
    eventListeners.clear();
    if (senderThread != null) {
      try {
        senderThread.join(2_000);
        if (senderThread.isAlive()) {
          senderThread.interrupt();
        }
      } catch (InterruptedException interrupted) {
        Thread.currentThread().interrupt();
      }
    }
    LOG.info("Stopped Besu observer; dropped {} observations", queue.droppedCount());
  }

  @Override
  public void onBlockAdded(final AddedBlockContext context) {
    if (context.getEventType() != AddedBlockContext.EventType.HEAD_ADVANCED) {
      return;
    }
    final BlockHeader header = context.getBlockHeader();
    emit(
        new ObservationPayload.BlockAccepted(
            header.getBlockHash().getBytes().toFastHex(true),
            header.getParentHash().getBytes().toFastHex(true),
            header.getNumber(),
            header.getTimestamp(),
            context.getBlockBody().getTransactions().size(),
            context.getEventType().name().toLowerCase(java.util.Locale.ROOT)));
  }

  @Override
  public void onBlockReorg(final AddedBlockContext context) {
    final BlockHeader header = context.getBlockHeader();
    emit(
        new ObservationPayload.BlockReorg(
            header.getBlockHash().getBytes().toFastHex(true),
            header.getParentHash().getBytes().toFastHex(true),
            header.getNumber()));
  }

  @Override
  public void onTransactionAdded(final Transaction transaction) {
    emit(new ObservationPayload.TransactionAdded(transaction.getHash().getBytes().toFastHex(true)));
  }

  @Override
  public void onTransactionDropped(final Transaction transaction, final String reason) {
    emit(new ObservationPayload.TransactionDropped(transaction.getHash().getBytes().toFastHex(true), reason));
  }

  @Override
  public void onSyncStatusChanged(final Optional<SyncStatus> syncStatus) {
    emit(
        syncStatus
            .<ObservationPayload>map(
                value -> new ObservationPayload.SyncStatus(
                    true, value.getCurrentBlock(), value.getHighestBlock()))
            .orElseGet(() -> new ObservationPayload.SyncStatus(false, null, null)));
  }

  @Override
  public void onBlockPropagated(PropagatedBlockContext propagatedBlockContext) {
    final BlockHeader header = propagatedBlockContext.getBlockHeader();
    emit(
        new ObservationPayload.BlockPropagated(
            header.getBlockHash().getBytes().toFastHex(true),
            header.getParentHash().getBytes().toFastHex(true),
            header.getNumber()));

  }

  @Override
  public void onConnect(PeerConnection connection) {
    final List<ObservationPayload.Capability> capabilities = connection.getAgreedCapabilities().stream()
        .map(BesuObserverPlugin::capability).toList();
    emit(
        new ObservationPayload.PeerConnected(
            connection.getPeer().getId().toHexString(),
            connection.getRemoteEnode().toString(),
            connection.inboundInitiated(),
            connection.getRemoteAddress().toString(),
            capabilities));
  }

  @Override
  public void onDisconnect(
      final PeerConnection connection,
      final org.apache.tuweni.bytes.Bytes reasonCode,
      final String reason,
      final boolean initiatedByPeer) {
    emit(
        new ObservationPayload.PeerDisconnected(
            connection.getPeer().getId().toHexString(),
            connection.getRemoteEnode().toString(),
            initiatedByPeer,
            reasonCode.toHexString(),
            reason));
  }

  private void onQbftMessage(
      final Capability capability, final org.hyperledger.besu.plugin.data.p2p.Message message) {
    if (!running.get()) {
      return;
    }
    final int code = message.getData().getCode();
    final byte[] payload = message.getData().getData().toArrayUnsafe();
    final QbftMessageMetadata metadata = QbftMessageMetadata.fromCode(code);
    emit(
        new ObservationPayload.PeerMessageReceived(
            message.getConnection().getPeer().getId().toHexString(),
            config.observerNode(),
            capability(capability),
            metadata.messageType(),
            code,
            payload.length,
            sha256(payload),
            metadata.height(),
            metadata.round(),
            metadata.decoding()));
  }

  private void onEthMessage(
      final Capability capability, final org.hyperledger.besu.plugin.data.p2p.Message message) {
    if (!running.get()) {
      return;
    }
    final int code = message.getData().getCode();
    final byte[] payload = message.getData().getData().toArrayUnsafe();
    final String type = ethMessageType(code);
    final String sender = message.getConnection().getPeer().getId().toHexString();
    final String receiver = config.observerNode();
    final ObservationPayload.Capability negotiated = capability(capability);
    final String hash = sha256(payload);
    // Emit one canonical visual event per protocol message. The payload hash is
    // only a digest of the raw wire payload; it is not a transaction or block
    // hash, so artifact_hash/block_hash remain absent until decoding is added.
    if (isTransactionMessage(code)) {
      emit(
          new ObservationPayload.TransactionMessageReceived(
              sender, receiver, negotiated, type, code, payload.length, hash, List.of(), "raw_only"));
    } else if (isBlockMessage(code)) {
      emit(
          new ObservationPayload.BlockMessageReceived(
              sender, receiver, negotiated, type, code, payload.length, hash, null, "raw_only"));
    } else {
      emit(
          new ObservationPayload.EthMessageReceived(
              sender, receiver, negotiated, type, code, payload.length, hash, null, "raw_only"));
    }
  }

  private static boolean isBlockMessage(final int code) {
    return code == 1 || code == 4 || code == 6 || code == 7;
  }

  private static boolean isTransactionMessage(final int code) {
    // eth/66-68: Transactions (2), NewPooledTransactionHashes (8),
    // GetPooledTransactions (9), and PooledTransactions (10).
    return code == 2 || code == 8 || code == 9 || code == 10;
  }

  private static String ethMessageType(final int code) {
    return switch (code) {
      case 1 -> "new_block_hashes";
      case 2 -> "transactions";
      case 3 -> "get_block_headers";
      case 4 -> "block_headers";
      case 5 -> "get_block_bodies";
      case 6 -> "block_bodies";
      case 7 -> "new_block";
      case 8 -> "new_pooled_transaction_hashes";
      case 9 -> "get_pooled_transactions";
      case 10 -> "pooled_transactions";
      default -> "eth_message_0x" + Integer.toHexString(code);
    };
  }

  private ObservationEnvelope healthObservation() {
    return envelope(new ObservationPayload.ObserverHealth(queue.size(), queue.droppedCount()));
  }

  private void emit(final ObservationPayload observation) {
    if (running.get()) {
      queue.offer(envelope(observation));
    }
  }

  private ObservationEnvelope envelope(final ObservationPayload observation) {
    return new ObservationEnvelope(
        SCHEMA_VERSION,
        config.observerNode(),
        bootId,
        sequence.incrementAndGet(),
        Instant.now(),
        null,
        TARGET_BESU_VERSION,
        PLUGIN_VERSION,
        observation);
  }

  private static ObservationPayload.Capability capability(final Capability capability) {
    return new ObservationPayload.Capability(capability.getName(), capability.getVersion());
  }

  private static String sha256(final byte[] payload) {
    try {
      return "0x" + HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(payload));
    } catch (NoSuchAlgorithmException impossible) {
      throw new IllegalStateException("SHA-256 is unavailable", impossible);
    }
  }

  private record ListenerRegistration(long id, java.util.function.LongConsumer remover) {
    void remove() {
      remover.accept(id);
    }
  }

  @Override
  public void onInitialSyncCompleted() {
    // TODO
    return;
  }

  @Override
  public void onInitialSyncRestart() {
    // TODO
    return;
  }

  @Override
  public void onTTDReached(boolean reached) {
    // TODO
    return;
  }

  @Override
  public void onBadBlockAdded(BlockHeader badBlockHeader, BadBlockCause cause) {
    // TODO
    return;
  }

  @Override
  public void onLogEmitted(LogWithMetadata logWithMetadata) {
    // TODO
    return;
  }

}
