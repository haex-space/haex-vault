# Data Model: Über-Seite

## About information

An ephemeral, read-only snapshot returned when the About view loads.

| Field                | Type                                                      | Meaning                                                                   | Availability                                               |
| -------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `deviceModel`        | optional string                                           | Manufacturer/platform model, distinct from the user-selected device alias | Platform dependent                                         |
| `memoryBytes`        | optional unsigned integer                                 | Installed physical memory                                                 | Platform dependent                                         |
| `processor`          | optional string                                           | Processor model/name                                                      | Platform dependent                                         |
| `graphicsAdapters`   | list of strings                                           | Names of available graphics adapters                                      | May be empty where no native source can report names       |
| `disks`              | list of `{ name?: string, totalBytes: unsigned integer }` | Reported disk capacities                                                  | Platform dependent; omit entries without a usable capacity |
| `operatingSystem`    | optional string                                           | Platform name and version                                                 | Platform dependent                                         |
| `architecture`       | optional string                                           | Runtime architecture                                                      | Platform dependent                                         |
| `kernelVersion`      | optional string                                           | Kernel version                                                            | Platform dependent                                         |
| `desktopEnvironment` | optional string                                           | Desktop environment                                                       | Desktop platforms only, when available                     |
| `windowSystem`       | optional string                                           | Window system/session                                                     | Desktop platforms only, when available                     |

The device alias comes from the existing settings device context, and the app version comes from the Tauri runtime API. They are not duplicated in this system information response.

## Display rules

- Omit optional scalar fields that are missing or blank.
- Omit empty graphics adapter and disk entries; do not render empty rows.
- List each disk once, not each mount: on Linux only block devices and the root, one entry per device; on Android only the data partition, without a name; on macOS one entry per volume name.
- Convert byte values to human-readable binary units in the UI using the app's existing formatting conventions.
- Keep this snapshot in memory only; do not persist it or include vault data.
