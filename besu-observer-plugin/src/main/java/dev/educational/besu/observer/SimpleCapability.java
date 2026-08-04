package dev.educational.besu.observer;

import org.hyperledger.besu.plugin.data.p2p.Capability;

record SimpleCapability(String name, int version) implements Capability {
  @Override
  public String getName() {
    return name;
  }

  @Override
  public int getVersion() {
    return version;
  }
}

