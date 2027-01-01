# Contract: the tools `desktop.*`

Entries of the action catalog with `runner: 'native'`, `confirmsItself`, bound to no window (ADR 0011). Scope `desktop.look`
for `desktop.session.start`, `desktop.look`, `desktop.elements` and `desktop.session.end`, `desktop.operate` for the others.

| Tool                    | Input                                              | Result                                                  |
| ----------------------- | -------------------------------------------------- | ------------------------------------------------------- |
| `desktop.session.start` | `purpose`                                          | abilities, screens with size                            |
| `desktop.look`          | `region?`, `always?`                               | picture and its id, or `unchanged` (FR-028)             |
| `desktop.elements`      | `window?`                                          | windows and numbered elements                           |
| `desktop.steps`         | `purpose`, `effect`, `picture?`, `steps` (1 to 20) | steps done, the failed one, a new picture if it changed |
| `desktop.program.open`  | `name`                                             | the program that was opened                             |
| `desktop.session.end`   | none                                               | none                                                    |

- **Steps**: `move`, `click` (button, count), `drag`, `scroll`, `type`, `keys`, `press_element`, `set_element_text`, `wait`
  (until the screen changes, 10 s at most).
- **`effect`**: `change`, or `final` for sending, buying, paying and deleting for good. The agent states it (FR-005).
- **Who is offered what**: nothing on Android and iOS and where the device has no ability for it (FR-021, FR-024);
  `desktop.look` only to models that take pictures (`NEED_IMAGES`). Without a picture there is no picture id, so such a model
  works with elements and keys only (FR-007).
- Everything read from the screen stands under `untrusted_screen_content`, as pages do under `untrusted_page_content`.

## Who asks when

| Call                                  | Manuell                               | Plan    | Auto |
| ------------------------------------- | ------------------------------------- | ------- | ---- |
| `session.start`                       | asks                                  | asks    | asks |
| `look`, `elements`                    | asks once per session, with the start | runs    | runs |
| `steps` with `change`, `program.open` | asks once per purpose, turn, program  | refused | runs |
| `steps` with `final`                  | asks                                  | refused | asks |

The start question names the agent, the model, and to whom the pictures go, or that they stay on the device (FR-009). In
Manuell it says that agreeing covers looking. It also says when the user's own movement cannot be noticed (FR-012).

A purpose is the agent's word. The question shows it as such, together with what HaexVault knows itself: the program in
front, where the system tells it, and the kinds of steps.

## Errors for the agent

The errors of the library by the same name, and `not_allowed` (right), `no_session`, `session_taken` (another agent has the
screen), `user_declined`, `no_answer`. An open
question is no error: it neither stops nor pauses the agent (FR-016a). One exception for `look`: while a window outside the password apps shows
entries, usernames, addresses or tags of the password manager, a profile without the right to passwords gets
`passwords_open` (FR-017).
