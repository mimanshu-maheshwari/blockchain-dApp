package dev.educational.besu.observer;

record QbftMessageMetadata(String messageType, Long height, Long round, String decoding) {
  static QbftMessageMetadata fromCode(final int code) {
    final String type =
        switch (code) {
          case 0x12 -> "proposal";
          case 0x13 -> "prepare";
          case 0x14 -> "commit";
          case 0x15 -> "round_change";
          default -> "other";
        };
    // Height and round use internal Besu QBFT codecs, not the public plugin API. Do not guess.
    return new QbftMessageMetadata(type, null, null, "raw_only");
  }
}

