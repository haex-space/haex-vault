# Contract: the stored appearance and the appearance file, versions 1 and 2

Extends `specs/035-appearance-and-fields/contracts/appearance-file.md`.

## Stored value (`appearance.theme`)

- Written: `{"v":2,"primary":…,"secondary":…,"tertiary":…,"window":…,"container":…,"text":…,"component":…,"windowHint":…}`
  (known fields only, this order).
- Read (lenient, as before): not JSON, not an object or a version other than 1 and 2 gives the default; one invalid field
  gives its default and the others stay; unknown fields are ignored. Version 1: `accent` is read as `primary`, the new
  fields are the defaults. If both `accent` and `primary` are present in one value, `primary` is used.

## File

```json
{
  "format": "haex-appearance",
  "v": 2,
  "colorScheme": "system",
  "appearance": { "v": 2, "primary": {…}, "secondary": {…}, "tertiary": {…}, "window": {…}, "container": {…},
                  "text": {…}, "component": {…}, "windowHint": false }
}
```

- Import is all or nothing and names the first cause (`notJson`, `notAppearance`, `version`, `field`) as before.
- The outer and the inner `v` must be equal and be 1 or 2, else `version`.
- Version 1: the fields are exactly `v, accent, window, container, text, component, windowHint`; the result is the
  version 2 appearance with `primary = accent` and the default `secondary` and `tertiary`. An unknown or missing field is
  `field` with the field's path.
- Version 2: the fields are exactly `v, primary, secondary, tertiary, window, container, text, component, windowHint`;
  a choice must be valid for its row (`secondary` and `tertiary` use the brand presets).
- Export always writes version 2 and never the word `accent`.
- Size limit stays 16 KiB.

## Action

`settings.appearance.set` input: any of `primary`, `secondary`, `tertiary`, `window`, `container`, `text`, `component`,
`windowHint`. Any other key is an error that names the key. Result and `adjustments` as before with the new control names.
