package dev.educational.besu.observer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import org.junit.jupiter.api.Test;

class QbftMessageMetadataTest {
  @Test
  void mapsPinnedIstanbul100CodesWithoutInventingConsensusCoordinates() {
    assertEquals("proposal", QbftMessageMetadata.fromCode(0x12).messageType());
    assertEquals("prepare", QbftMessageMetadata.fromCode(0x13).messageType());
    assertEquals("commit", QbftMessageMetadata.fromCode(0x14).messageType());
    assertEquals("round_change", QbftMessageMetadata.fromCode(0x15).messageType());
    assertEquals("other", QbftMessageMetadata.fromCode(0x99).messageType());
    assertNull(QbftMessageMetadata.fromCode(0x12).height());
    assertNull(QbftMessageMetadata.fromCode(0x12).round());
    assertEquals("raw_only", QbftMessageMetadata.fromCode(0x12).decoding());
  }
}

