# DESIGN.md: how haex-vault looks and behaves

<!--
  Rules for this document:
  - It names tokens, components and layouts. Values stay in the code.
  - Every component and layout names its source path.
  - The shared UI layer does not currently ship a DESIGN.md; this document records
    the haex-vault choices until that shared guide exists.
-->

**Extends**: none. The app uses the Shadcn and Ui components and theme from the
`haex-ui` Nuxt layer pinned in `nuxt.config.ts`; that layer has no design guide
at the pinned revision.

## 1. Character

haex-vault is a local-first application for managing private data and connected
devices. Its interface uses the shared theme for consistent controls, keeps
routine actions quiet, and makes destructive or security-sensitive actions
explicit.

## 2. Colour and tokens

**Values live in**: `src/assets/css/tailwind.css` and the pinned `haex-ui` theme.

| Token / role                                  | Use                                          |
| --------------------------------------------- | -------------------------------------------- |
| `background`, `foreground`                    | Main surfaces and text                       |
| `card`, `popover` and their foregrounds       | Raised surfaces and their text               |
| `primary` and `primary-foreground`            | Main actions, active state and focus         |
| `muted`, `hover` and their foregrounds        | Neutral supporting surfaces and hover states |
| `secondary`, `tertiary` and their foregrounds | Brand roles; never a neutral grey            |
| `border`, `input`, `ring`                     | Control boundaries and keyboard focus        |
| `destructive`, `error`                        | Irreversible actions and failures            |
| `success`, `warning`                          | Completion and caution states                |

The three brand roles (`primary`, `secondary`, `tertiary`) are the colours the person chooses in the
appearance settings; the wordmark gradient on the landing page runs from `primary` to `secondary`.

Use the named theme utilities. Do not add literal colours or Tailwind palette
colours to app components. Status colours describe status; they are not brand
accents.

## 3. Typography

Use the theme's sans-serif text styles and Tailwind type utilities. Use
monospace styling only for technical values such as identifiers, paths and
diagnostic output. Text sizes and line heights remain in the theme and utility
classes.

## 4. Components

**Shared components live in**: the pinned `haex-ui` layer, under
`haextension/packages/haex-ui/components` at the revision in `nuxt.config.ts`.

| Component                       | Use it for                                                                                                                                  | Variants                                                                                                                                  | States and behaviour                                                                                                                                                                                                                                                                                                    | Path                                                    |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `UiButton`                      | Actions                                                                                                                                     | Layer-provided variants                                                                                                                   | Disabled and loading states; destructive actions use the destructive variant                                                                                                                                                                                                                                            | `haex-ui/components/ui/button/index.vue`                |
| `UiButtonDelete`                | Compact delete actions                                                                                                                      | Labelled icon action                                                                                                                      | Disabled when the target is unavailable                                                                                                                                                                                                                                                                                 | `haex-ui/components/ui/button/delete.vue`               |
| `UiInput` and `UiInputPassword` | Text and secret entry                                                                                                                       | Layer-provided input options                                                                                                              | Labelled; validation and disabled state stay with the field                                                                                                                                                                                                                                                             | `haex-ui/components/ui/input/index.vue`, `password.vue` |
| `UiSelectAction`                | Choosing a vault with its primary action                                                                                                    | Options with labels and descriptions                                                                                                      | Selection and action are one control                                                                                                                                                                                                                                                                                    | `haex-ui/components/ui/select-action/index.vue`         |
| `ShadcnAlertDialog*`            | Confirming destructive actions                                                                                                              | Header, content, description, cancel and action                                                                                           | Modal confirmation with explicit cancel and confirm actions                                                                                                                                                                                                                                                             | `haex-ui/components/shadcn/alert-dialog/`               |
| `ShadcnSheet*`                  | Multi-step or full-form flows                                                                                                               | Layer-provided sheet sizes                                                                                                                | Dismissal follows the operation's safety requirements                                                                                                                                                                                                                                                                   | `haex-ui/components/shadcn/sheet/`                      |
| `SettingsLogEntry`              | One entry of a log or message list                                                                                                          | Kind (error, warning, success, information), optional origin and detail                                                                   | Kind shown as text and status colour; opens on click when the list offers details                                                                                                                                                                                                                                       | `src/components/settings/LogEntry.vue`                  |
| `SettingsGroup`                 | A boxed list of rows with an optional label                                                                                                 | Label                                                                                                                                     | Label above the box                                                                                                                                                                                                                                                                                                     | `src/components/settings/Group.vue`                     |
| `SettingsRow`                   | One row of a group: icon, title, one line of description, a control on the right                                                            | `to` (whole row is a button ending in a chevron), `inline` (control stays beside the text), slots `description` and `backdrop`            | Wraps its control below the text on a narrow container; height stays the same                                                                                                                                                                                                                                           | `src/components/settings/Row.vue`                       |
| `SettingsField`                 | The width of a text field inside a settings row                                                                                             | Sizes xs to xl                                                                                                                            | Whole row width on a narrow container                                                                                                                                                                                                                                                                                   | `src/components/settings/Field.vue`                     |
| `SettingsSelect`                | A select inside a settings row                                                                                                              | Options with labels                                                                                                                       | Follows the row width like `SettingsField`                                                                                                                                                                                                                                                                              | `src/components/settings/Select.vue`                    |
| `SettingsProviderRow`           | One provider (a CLI vendor or an endpoint) in the list of providers; the whole row opens the provider's view                                | Vendor, endpoint                                                                                                                          | State line with a tone dot (ready, warning, error, switched off, neutral) and always its text, optional update mark, chevron; same height in every state; no action button                                                                                                                                              | `src/components/settings/ProviderRow.vue`               |
| `SettingsProviderAddSection`    | The last group of the list of providers: the row "Add provider" and, opened, the vendors not connected yet and the OpenAI-compatible server | Closed, choosing, endpoint form                                                                                                           | The form has Cancel and Add; a wrong address stands under its field; nothing is created before Add                                                                                                                                                                                                                      | `src/components/settings/provider/AddSection.vue`       |
| `ShadcnPopover*`                | Floating panels anchored to a trigger                                                                                                       | Trigger, content                                                                                                                          | Anchoring, outside click, Escape and focus return come from the layer                                                                                                                                                                                                                                                   | `haex-ui/components/shadcn/popover/`                    |
| `UiDrawerModal`                 | A panel that is a bottom drawer on a small screen and a modal on a large one                                                                | Title, content, optional footer                                                                                                           | Scrolling content; dismissed by outside click and Escape unless made non-dismissible                                                                                                                                                                                                                                    | `haex-ui/components/ui/drawer/modal.vue`                |
| `ChatModelPicker`               | Choosing the chat's model and its reasoning level from the composer                                                                         | Popover on a regular window, drawer with a close button on a compact one                                                                  | The picker opens while the composer is busy, no model is offered or a model load is pending; model rows, stars and reasoning levels are locked. A model, a level or a star applies at once and the picker stays open. Favorites are stored once per vault; two devices starring at the same moment keep the later write | `src/components/chat/ModelPicker.vue`                   |
| `ChatModelPickerBody`           | The picker's layout: rail, list and reasoning panel in one row, a footer for the approval mode                                              | Regular (three regions in a row), compact (chips, list, levels section in a column)                                                       | Same content in both shells                                                                                                                                                                                                                                                                                             | `src/components/chat/ModelPickerBody.vue`               |
| `ChatPermissionModeSwitch`      | Setting the approval mode of the chat (plan, manual, auto) from the picker footer                                                           | A button with the active mode opens a popover of icon options; hover or focus previews a mode's description; the popover keeps one height | Unavailable only while the mode is saved or no device is known; changeable while the composer is busy                                                                                                                                                                                                                   | `src/components/chat/PermissionModeSwitch.vue`          |
| `ChatModelPickerRail`           | Narrowing the model list to Favorites or one provider, and opening the AI settings                                                          | Vertical icon column, horizontal chips                                                                                                    | The selected entry shows a bar or fill and `aria-current`, not colour alone; every entry has an accessible name                                                                                                                                                                                                         | `src/components/chat/ModelPickerRail.vue`               |
| `ChatModelPickerList`           | Model rows (name, the check of the chosen model right behind it, star and shortcut hint in fixed slots on the right) and "Show more"        | One provider, Favorites, search results                                                                                                   | States: chosen, focused, disabled, starred. Star visible on hover and keyboard focus, always when set. Shortcut hint only on the first five rows of a regular window                                                                                                                                                    | `src/components/chat/ModelPickerList.vue`               |
| `ChatModelPickerReasoning`      | The reasoning levels of the chosen model                                                                                                    | Check-mark list with "Auto" first                                                                                                         | States: selectable (levels), managed and unknown (a text), hidden (nothing); empty while a model load is pending                                                                                                                                                                                                        | `src/components/chat/ModelPickerReasoning.vue`          |
| `PermissionWarning`             | A caution about what a permission reaches: a program on this computer, a device in the network, a program it starts                         | `caution`, `danger` (every port, the shell)                                                                                               | Triangle and text carry the meaning, never colour alone; `role="alert"`                                                                                                                                                                                                                                                 | `src/components/extensions/PermissionWarning.vue`       |

Prefer these shared components over new local controls. Native buttons may be
used for compact text actions in an existing status or banner component when a
shared button would add visual weight; keep the accessible name and keyboard
behaviour.

## 5. Layouts

| Layout            | Use it for                                         | Regions                                                                                                                                                                                                                                                                                                                                                                                                           | Path                                                                                                    |
| ----------------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Landing           | Vault selection, creation and import               | Brand, welcome content and the selected vault actions                                                                                                                                                                                                                                                                                                                                                             | `src/pages/index.vue`                                                                                   |
| Workspace shell   | Open app windows and navigation                    | Window controls, app content, sidebar and dock                                                                                                                                                                                                                                                                                                                                                                    | `src/components/wm/`                                                                                    |
| Chat workspace    | Chat and session work                              | Conversation, composer and optional sidebar                                                                                                                                                                                                                                                                                                                                                                       | `src/pages/chat/[instance].vue`, `src/components/chat/SidebarLayout.vue`                                |
| Chat model picker | Choosing model and reasoning level in the composer | Rail, model list and reasoning panel in one row, footer with the approval mode; chips above the list and the levels below it on a compact window                                                                                                                                                                                                                                                                  | `src/components/chat/ModelPicker.vue`, `src/components/chat/ModelPickerBody.vue`                        |
| Provider view     | Everything about one provider on a page of its own | Groups in a fixed order (status, setup, models), the first one labelled with the provider's name, with the provider's actions and its on/off switch (last) in its status row (an endpoint's view has address and write-only key rows there too), and the models as a filterable list with star and switch per model, favorites first and hidden ones last; back arrow to the list; one column on a compact window | `src/components/settings/provider/VendorView.vue`, `src/components/settings/provider/ProviderRoute.vue` |

Use the existing page and workspace shell structure. Spacing and corner radii
come from the theme's `--spacing` and `--radius` tokens and Tailwind utilities.
Responsive layout uses the configured Tailwind breakpoints. **[OPEN: the
project has no documented maximum content width or breakpoint policy.]**

## 6. Interaction and feedback

- **Success**: show the resulting state change; use a toast only when the
  outcome would otherwise be unclear.
- **Action errors**: use the app toast service and keep the operation available
  for retry when it is safe.
- **Wrong input**: keep the field labelled and disable confirmation until its
  required value is valid; explain validation inline when needed.
- **Loading and empty**: use the shared loading state and a short empty-state
  explanation with the available next action.
- **Destructive action**: explain permanence and scope before confirmation.
  Vault deletion requires typing the exact vault name.
- **Keyboard and focus**: retain the shared components' focus treatment and
  keyboard interaction; every icon-only action needs an accessible label.

## 7. Do and don't

- Do use the existing shared building block when it covers the interaction.
- Do keep user-facing strings in the locale files.
- Don't introduce a page-local style variant when a shared component can be
  extended to cover it.
- Don't use colour alone to communicate status or validity.

## 8. Exceptions

| Place                                   | What it may do differently                          | Why                                                                       |
| --------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------------------- |
| `src/components/chat/StatusBanners.vue` | Uses compact native text buttons for inline actions | These actions stay within the status line and preserve its compact layout |

## 9. Checks

There is no automated design check yet. The rule most in need of a check is
preventing literal or palette colours in app components while allowing the
theme stylesheet to define token values.
