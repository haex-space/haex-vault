# Quickstart: Readable Contact Names

## Prerequisites

- Run the app with a vault that can create and edit contacts.
- Have one vault address whose contact has no user-provided name and one contact with a saved name.

## Scenarios

1. **Stable generated name**: Resolve the same vault address in the contacts overview, contact editor, and file-share picker. Confirm the same readable given/family pair is shown each time and after reopening the vault.
2. **User name precedence**: Enter a user's own name or an existing contact name, refresh the contact and file-browser views, and confirm those values stay visible instead of generated values.
3. **Own contact onboarding**: Create a fresh vault. Confirm its local contact remains “Ich”, the generated pair is prefilled in the first-open contact step, and replacing it with a real name is retained. Open the own contact editor and confirm the fields remain editable.
4. **Unnamed import**: Accept a contact share carrying a vault address but no user name. Confirm the generated pair appears in the contact overview and can be replaced in the editor.
5. **File sharing**: Open the file browser and the share recipient picker for a named contact and a nameless address-bearing contact. Confirm the current saved name or generated pair is used and the vault address remains the selected identity.
6. **Legacy contact**: Open a pre-existing address-bearing contact with empty name fields. Confirm it receives the stable generated pair without changing another contact's user-provided name.
7. **Multiple share recipients**: Select several contacts in the share dialog. Confirm each gets a default read level, change one level, deselect one contact, and save. With every contact deselected, confirm saving leaves the share with no recipients.
8. **Contact filter**: In “Meine Dateifreigaben”, select one or more contacts and confirm only shares granted to at least one selected contact remain. Clear the contact selection and confirm all shares return.
