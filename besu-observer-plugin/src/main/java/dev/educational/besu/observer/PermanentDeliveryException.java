package dev.educational.besu.observer;

import java.io.IOException;

final class PermanentDeliveryException extends IOException {
  PermanentDeliveryException(final String message) {
    super(message);
  }
}
