package dev.educational.besu.observer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.junit.jupiter.api.Test;

/**
 * Guards the single-source-of-truth rule: the versions the plugin reports must come from the build,
 * and the observation schema version must match the one declared in besu-net.toml.
 */
class BuildInfoTest {
  private static final Path SETTINGS = Path.of("..", "besu-net.toml");

  @Test
  void versionsComeFromTheBuildRatherThanADefault() {
    assertNotEquals("unknown", BuildInfo.besuVersion(), "besuVersion must be injected by Gradle");
    assertNotEquals(
        "unknown", BuildInfo.pluginVersion(), "pluginVersion must be injected by Gradle");
  }

  @Test
  void besuVersionMatchesTheRepositorySettings() throws IOException {
    assertEquals(
        setting("\\[versions\\]", "besu"),
        BuildInfo.besuVersion(),
        "gradle.properties/besuVersion has drifted from besu-net.toml");
  }

  @Test
  void pluginVersionMatchesTheRepositorySettings() throws IOException {
    assertEquals(
        setting("\\[versions\\]", "plugin"),
        BuildInfo.pluginVersion(),
        "gradle.properties/pluginVersion has drifted from besu-net.toml");
  }

  /**
   * The observation schema version is a wire contract compiled into this plugin, the Rust collector,
   * and the visualizer. besu-net.toml records it so the three cannot silently diverge.
   */
  @Test
  void schemaVersionMatchesTheRepositorySettings() throws IOException {
    assertEquals(
        setting("\\[schema\\]", "observation"),
        String.valueOf(BesuObserverPlugin.SCHEMA_VERSION),
        "SCHEMA_VERSION has drifted from [schema].observation in besu-net.toml");
  }

  /** Read {@code key} from the given section of besu-net.toml without a TOML dependency. */
  private static String setting(final String section, final String key) throws IOException {
    assertTrue(Files.exists(SETTINGS), "besu-net.toml not found at " + SETTINGS.toAbsolutePath());
    final String contents = Files.readString(SETTINGS);
    final Matcher sectionMatcher = Pattern.compile(section).matcher(contents);
    assertTrue(sectionMatcher.find(), "section " + section + " not found in besu-net.toml");
    final String remainder = contents.substring(sectionMatcher.end());
    final Matcher matcher =
        Pattern.compile("^\\s*" + key + "\\s*=\\s*\"?([^\"\\r\\n#]+?)\"?\\s*(?:#.*)?$", Pattern.MULTILINE)
            .matcher(remainder);
    assertTrue(matcher.find(), "key " + key + " not found under " + section);
    return matcher.group(1).trim();
  }
}
