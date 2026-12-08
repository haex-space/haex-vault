// The colour fields of the appearance settings (spec 035-appearance-and-fields, data-model.md
// "Farbfelder"). Hue and chroma are OKLCH; the language key of each is `settings.appearance.preset.<id>`.

/** `cDark`: the chroma in the dark scheme where it differs from `c` (the layer's defaults for the
 * secondary and tertiary role are a hair less saturated in the dark; spec 116, research D3). */
export type Preset = { id: string; h: number; c: number; cDark?: number }

/** The colour fields of the three brand roles (primary, secondary, tertiary). */
export const BRAND_PRESETS: readonly Preset[] = [
  { id: 'sky', h: 237, c: 0.17 },
  { id: 'teal', h: 180, c: 0.17 },
  { id: 'blue', h: 255, c: 0.17 },
  { id: 'violet', h: 300, c: 0.17 },
  { id: 'pink', h: 350, c: 0.17 },
  { id: 'fuchsia', h: 322, c: 0.21, cDark: 0.2 },
  { id: 'red', h: 25, c: 0.17 },
  { id: 'orange', h: 55, c: 0.17 },
  { id: 'yellow', h: 95, c: 0.17 },
  { id: 'gold', h: 90, c: 0.17, cDark: 0.16 },
  { id: 'green', h: 150, c: 0.17 },
  { id: 'neutral', h: 0, c: 0 },
]

export const TINT_PRESETS: readonly Preset[] = [
  { id: 'neutral', h: 0, c: 0 },
  { id: 'warm', h: 60, c: 0.02 },
  { id: 'cool', h: 240, c: 0.02 },
  { id: 'green', h: 150, c: 0.02 },
  { id: 'violet', h: 300, c: 0.02 },
  { id: 'rose', h: 10, c: 0.02 },
]

export const presetKey = (id: string) => `settings.appearance.preset.${id}`
