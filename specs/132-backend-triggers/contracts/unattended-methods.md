# Contract: what a run without a frame may call

Each method keeps its own permission check. A method not listed answers "not supported".

| Area            | Methods                                                                                                                                   |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Database        | `extension_database_query`, `_execute`, `_transaction`                                                                                    |
| Extension store | `extension_web_storage_get_item`, `_set_item`, `_remove_item`, `_keys`, `_clear`                                                          |
| Web             | `extension_web_fetch`                                                                                                                     |
| Files           | `extension_filesystem_exists`, `_stat`, `_read_dir`, `_read_file`, `_write_file`, `_mkdir`, `_remove`, `_rename`, `_copy`, `_known_paths` |
| Mail            | every `extension_mail_*` except `_start_watch` and `_stop_watch`                                                                          |
| Contacts        | `extension_contacts_list`, `_read`, `_search`, `_photo`                                                                                   |
| Passwords       | `extension_password_list`, `_read`, `_create`, `_update`, `_delete`                                                                       |
| Remote storage  | `extension_remote_storage_list`, `_list_backends`, `_upload`, `_download`, `_delete`                                                      |
| Notifications   | `extension_notifications_show`, `_dismiss`                                                                                                |
| Own information | `extension_get_info`, `extension_context_get`, `extension_logging_read`, `_write`, `extension_permissions_check_*`                        |

A test pins the list: every name in it exists in the bridge allowlist, and every other bridge method is refused for an
unattended session.
