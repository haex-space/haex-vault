// An example surface: a backend uses the helpers it needs, so not every one is used here.
#![allow(dead_code)]

//! The host, as a backend sees it: one function, `call`, that runs a method of the frontend bridge. Only the
//! methods in [`names`] exist for a backend; any other answers "not supported". Every request is checked
//! against the extension's own permissions, as if the frame had sent it.

use serde_json::{json, Value};

use crate::haex::backend::host;

/// The error of a host call: the bridge's `{code, message, details}`.
#[derive(Debug, Clone, PartialEq)]
pub struct HostError {
    pub code: i64,
    pub message: String,
    /// The whole error as the host sent it.
    pub raw: Value,
}

impl HostError {
    /// `1004`: the host is asking the user. End the call; the caller repeats it after the answer, so a
    /// backend must make every request that may prompt before its first write.
    pub fn is_prompt(&self) -> bool {
        self.code == 1004
    }
}

/// The methods a backend may call in the first version of the interface.
pub mod names {
    pub const DATABASE_QUERY: &str = "extension_database_query";
    pub const DATABASE_EXECUTE: &str = "extension_database_execute";
    pub const DATABASE_TRANSACTION: &str = "extension_database_transaction";
    pub const PERMISSIONS_CHECK_DATABASE: &str = "extension_permissions_check_database";
    pub const STORAGE_GET_ITEM: &str = "extension_web_storage_get_item";
    pub const STORAGE_SET_ITEM: &str = "extension_web_storage_set_item";
    pub const STORAGE_REMOVE_ITEM: &str = "extension_web_storage_remove_item";
    pub const STORAGE_CLEAR: &str = "extension_web_storage_clear";
    pub const STORAGE_KEYS: &str = "extension_web_storage_keys";
    pub const LOGGING_WRITE: &str = "extension_logging_write";
    pub const LOGGING_READ: &str = "extension_logging_read";
    pub const GET_INFO: &str = "extension_get_info";
    pub const CONTEXT_GET: &str = "extension_context_get";
}

/// Runs `method` with `params` and returns its result.
pub fn call(method: &str, params: &Value) -> Result<Value, HostError> {
    match host::call(method, &params.to_string()) {
        Ok(result) => Ok(serde_json::from_str(&result).unwrap_or(Value::Null)),
        Err(error) => {
            let raw: Value = serde_json::from_str(&error).unwrap_or_else(|_| json!({ "message": error }));
            Err(HostError {
                code: raw["code"].as_i64().unwrap_or(0),
                message: raw["message"].as_str().unwrap_or("the host refused the request").to_owned(),
                raw,
            })
        }
    }
}

/// `localStorage`-like storage of this extension: the item, or `None` when there is none.
pub fn storage_get(key: &str) -> Result<Option<String>, HostError> {
    let value = call(names::STORAGE_GET_ITEM, &json!({ "key": key }))?;
    Ok(value.as_str().map(str::to_owned))
}

pub fn storage_set(key: &str, value: &str) -> Result<(), HostError> {
    call(names::STORAGE_SET_ITEM, &json!({ "key": key, "value": value })).map(|_| ())
}

pub fn storage_remove(key: &str) -> Result<(), HostError> {
    call(names::STORAGE_REMOVE_ITEM, &json!({ "key": key })).map(|_| ())
}

pub fn storage_clear() -> Result<(), HostError> {
    call(names::STORAGE_CLEAR, &json!({})).map(|_| ())
}

pub fn storage_keys() -> Result<Vec<String>, HostError> {
    let keys = call(names::STORAGE_KEYS, &json!({}))?;
    Ok(keys
        .as_array()
        .map(|list| list.iter().filter_map(|k| k.as_str().map(str::to_owned)).collect())
        .unwrap_or_default())
}
