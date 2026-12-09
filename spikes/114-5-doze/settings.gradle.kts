// Spike 114 S5 (throwaway, never merged): a relay subscription on the phone in Doze.
pluginManagement { repositories { google(); mavenCentral(); gradlePluginPortal() } }
dependencyResolutionManagement { repositories { google(); mavenCentral() } }
rootProject.name = "doze-probe"
include(":app")
