# Data model: Several accounts per provider

No new table, column or migration.

## `providers`, rows with `kind = 'cli_delegate'`

| Column         | Today                                                    | With this feature                                                                                |
| -------------- | -------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `id`           | the provider                                             | the account                                                                                      |
| `adapter`      | the vendor; one row per vendor is used                   | the vendor; any number of rows                                                                   |
| `name`         | the vendor's label                                       | the same; from the second account on with a number that is unique among the vendor's accounts    |
| `display_name` | what the person typed                                    | unchanged; two accounts may have the same                                                        |
| `credentials`  | Claude token, Codex `auth.json`, empty marker for Abacus | the same; Abacus rows written by this version hold the marker `own`. NULL still means signed out |

## The Abacus entry in the password manager

| Field     | First account            | Further accounts | Entry from before |
| --------- | ------------------------ | ---------------- | ----------------- |
| tag       | `haex-delegate-abacusai` | the same         | the same          |
| `kind`    | `device_code`            | `device_code`    | `device_code`     |
| `device`  | `vault`                  | the provider id  | `vault`           |
| `account` | the provider id          | the provider id  | absent            |

"First" means that no other account holds the `vault` entry when the account's first credential is saved. The `device` value
of an account does not change later. If two devices each save a first account before they sync, both entries have
`device = vault` and differ in `account`.

**Read** for provider `p`: see [research R2](./research.md#r2-the-abacus-credential-names-its-account).

**Save** for `p`: write the new entry, then delete the older entries with `account = p`, and the entries without `account` if `p` was
the row allowed to use them.

**Delete** for `p` (sign out, remove): the same entries as in "save", without writing one.

## A sign-in in progress (memory only)

`vendor`, a session id, and the target: `New { name }` or `Existing { provider id }`. At most one per vendor.

States: `waiting` → `writing` → ended, or `waiting` → ended (cancelled, failed). Sign out and remove of the target account are
refused while its sign-in is open; other accounts are not affected.

## A device with an older version

It receives all rows and deletes none by receiving them. It shows and uses one row per vendor. What the person does there:

| Action there         | Claude Code, Codex                                     | Abacus AI                                                                         |
| -------------------- | ------------------------------------------------------ | --------------------------------------------------------------------------------- |
| sends a message      | each account's models work with their own sign-in      | the accounts all run with the first account's entry                               |
| signs in             | the sign-in of the **oldest** account is overwritten   | the row with the smallest id gets the new sign-in, **the other rows are deleted** |
| signs out            | **every** account of the vendor is signed out          | the same; every entry of the vendor is deleted                                    |
| removes the provider | one account is deleted, and the program on that device | the same                                                                          |

The older version reads only the entry with `device = vault`. Once the first account is removed, on any device, that entry is
gone and the remaining accounts have another `device` value: Abacus is not connected there until the person signs in on that
device (with the effect of "signs in" above) or updates it.

The older version has no check that could stop this. The tests listed in [tasks.md](./tasks.md) reproduce its writes on a vault
with two accounts and prove that this version reads the result without using a wrong account.

One thing can fail: the older version's sign-in moves the models of the rows it deletes to the surviving row. A chat that had
selected such a model can report it as not found until a refresh of the survivor's models succeeds; the refresh is skipped
for a disabled account and keeps the old list when the request fails. Choosing another model ends the state.
