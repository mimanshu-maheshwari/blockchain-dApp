package dev.educational.besu.observer;

import java.io.IOException;
import java.io.InputStream;
import java.util.Properties;

/**
 * Versions this plugin was built against.
 *
 * <p>The values come from {@code version.properties}, which Gradle generates from
 * {@code -PbesuVersion} / {@code -PpluginVersion}. Those are supplied by the besu-net CLI from
 * {@code besu-net.toml}, so the version is declared in exactly one place rather than duplicated in
 * Java source. The jar manifest is used as a fallback, and only if both are unavailable does a
 * literal appear at all.
 */
public final class BuildInfo {
  private static final String RESOURCE = "/version.properties";
  private static final String UNKNOWN = "unknown";

  private static final Properties PROPERTIES = load();

  private BuildInfo() {}

  /** The Besu release whose plugin API this build compiled against. */
  public static String besuVersion() {
    return lookup("besuVersion", BuildInfo.class.getPackage().getSpecificationVersion());
  }

  /** This plugin's own version. */
  public static String pluginVersion() {
    return lookup("pluginVersion", BuildInfo.class.getPackage().getImplementationVersion());
  }

  private static String lookup(final String key, final String fallback) {
    final String value = PROPERTIES.getProperty(key);
    if (value != null && !value.isBlank()) {
      return value;
    }
    return fallback != null && !fallback.isBlank() ? fallback : UNKNOWN;
  }

  private static Properties load() {
    final Properties properties = new Properties();
    try (InputStream stream = BuildInfo.class.getResourceAsStream(RESOURCE)) {
      if (stream != null) {
        properties.load(stream);
      }
    } catch (final IOException e) {
      // A missing or unreadable resource is not fatal: the accessors fall back
      // to the manifest and then to "unknown".
    }
    return properties;
  }
}
