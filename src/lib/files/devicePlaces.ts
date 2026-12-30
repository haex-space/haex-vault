/** The places and drives of this device a folder dialog starts with. */
export type DevicePlace = {
  key: string
  /** The known place's name or the drive's label. */
  name: string
  label: string
  path: string
}

/** The part of the file browser's `Sources` the rows come from. */
type DeviceSources = {
  known: { name: string; path: string }[]
  drives: { id: string; label: string | null; path: string | null }[]
}

export function devicePlaces(
  sources: DeviceSources,
  placeLabel: (name: string) => string,
): DevicePlace[] {
  return [
    ...sources.known.map((place) => ({
      key: `known:${place.path}`,
      name: place.name,
      label: placeLabel(place.name),
      path: place.path,
    })),
    // Only mounted drives have a folder to pick (spec 064).
    ...sources.drives.flatMap((drive) =>
      drive.path === null
        ? []
        : [
            {
              key: `drive:${drive.id}`,
              name: drive.label ?? drive.path,
              label: drive.label ?? drive.path,
              path: drive.path,
            },
          ],
    ),
  ]
}
