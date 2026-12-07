//! The password functions of extensions (spec 017, US10, T105, FR-053, research R21): a thin
//! adapter onto the password manager's service (spec 034, `contracts/access.md`). The extension is
//! the caller (`Caller::Extension`), its `passwords` permissions are its grants, and every rule
//! Z1–Z13 is the service's, not this module's.
//!
//! A refusal asks the user only for a permission the extension holds in the state "ask" (declared
//! in its manifest and not ticked at install, or remembered so); without one it is 1002 (Z3).

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::error::HaexError;
use crate::extensions::bridge::blocking::block_on;
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::extensions::permissions::store::candidates;
use crate::extensions::permissions::{
    Action, Permission, PermissionKind, PermissionStatus, Target,
};
use crate::passwords::access::{Caller, Grant, GrantAction, Scope};
use crate::passwords::ids::fold;
use crate::passwords::kind::Kinds;
use crate::passwords::service::{Headers, PasswordsService};

mod sdk_shape;

use sdk_shape::{full, input_of, item_id, summary};

pub const MODULE: &str = module_path!();

fn invalid(message: &str) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Validation, message)
}

fn unavailable() -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Database, "passwords unavailable")
}

/// The stored text of a `passwords` target.
fn target_text(target: &Target) -> Option<String> {
    match target {
        Target::Any => Some("*".to_owned()),
        Target::Tag(tag) => Some(tag.clone()),
        _ => None,
    }
}

/// The calling extension's `passwords` permissions on this device: remembered and held in memory.
fn permissions(ctx: &CallContext) -> Result<Vec<Permission>, BridgeError> {
    let (extension_id, device) = (ctx.session.extension_id, ctx.device);
    let mut permissions = ctx
        .db
        .read_blocking(move |q| {
            candidates(q, extension_id, PermissionKind::Passwords, device).map_err(Into::into)
        })
        .map_err(|_| unavailable())?;
    permissions.extend(
        ctx.host
            .permissions
            .temporary(extension_id, PermissionKind::Passwords),
    );
    Ok(permissions)
}

fn denies_all(permissions: &[Permission]) -> bool {
    permissions
        .iter()
        .any(|p| p.status == PermissionStatus::Denied && p.target == Target::Any)
}

/// The (folded) tags of the denied permissions, whatever their action.
fn denied_tags(permissions: &[Permission]) -> BTreeSet<&str> {
    permissions
        .iter()
        .filter(|p| p.status == PermissionStatus::Denied)
        .filter_map(|p| match &p.target {
            Target::Tag(tag) => Some(tag.as_str()),
            _ => None,
        })
        .collect()
}

/// The grants of the service: every granted permission. A denied `*` takes them all away. A denied
/// tag hides the entries carrying it from a `*` grant and voids a grant for the same tag (FR-017),
/// but an entry that also carries another granted tag stays visible through that one.
pub fn grants_of(permissions: &[Permission]) -> Vec<Grant> {
    if denies_all(permissions) {
        return Vec::new();
    }
    let denied = denied_tags(permissions);
    permissions
        .iter()
        .filter(|p| p.status == PermissionStatus::Granted)
        .filter_map(|p| {
            let action = match p.action {
                Action::Read => GrantAction::Read,
                Action::ReadWrite => GrantAction::ReadWrite,
                _ => return None,
            };
            let scope = match &p.target {
                Target::Any => Scope::all_except(&denied),
                Target::Tag(tag) if denied.contains(tag.as_str()) => return None,
                Target::Tag(tag) => Scope::tags([tag]),
                _ => return None,
            };
            Some(Grant::new(action, scope))
        })
        .collect()
}

/// The answer to a refusal of the service: a question for a permission in the state "ask" that
/// would cover the call (one of `tags` first, for a write that names them), else 1002. No answer
/// could help under a denied `*`, for a call that `adds` a denied tag to an entry, or for a
/// permission on a denied tag (`grants_of` voids it), so none of these is asked.
fn refused(
    permissions: &[Permission],
    write: bool,
    tags: &[String],
    adds: &[String],
) -> BridgeError {
    let denied = denied_tags(permissions);
    if denies_all(permissions) || adds.iter().any(|tag| denied.contains(fold(tag).as_str())) {
        return BridgeError::new(ExtensionErrorCode::PermissionDenied, "permission denied");
    }
    let needed = if write {
        Action::ReadWrite
    } else {
        Action::Read
    };
    let asking: Vec<&Permission> = permissions
        .iter()
        .filter(|p| p.status == PermissionStatus::Ask && p.action.covers(&needed))
        .filter(|p| !matches!(&p.target, Target::Tag(tag) if denied.contains(tag.as_str())))
        .collect();
    let names = |p: &Permission| match &p.target {
        Target::Any => true,
        Target::Tag(tag) => tags.iter().any(|t| fold(t) == *tag),
        _ => false,
    };
    let chosen = asking
        .iter()
        .copied()
        .find(|p| names(p))
        .or_else(|| asking.first().copied().filter(|_| tags.is_empty()));
    match chosen.and_then(|p| target_text(&p.target)) {
        Some(target) => BridgeError::new(
            ExtensionErrorCode::PermissionPromptRequired,
            "permission required",
        )
        .with_details(json!({
            "resourceType": "passwords",
            "action": if write { "readWrite" } else { "read" },
            "target": target,
        })),
        None => BridgeError::new(ExtensionErrorCode::PermissionDenied, "permission denied"),
    }
}

/// Maps a failure of the service; no message carries a value of the entry (Z10). `tags` are the
/// submitted tags, `adds` those of them the entry does not carry yet.
fn map_error(
    error: HaexError,
    permissions: &[Permission],
    write: bool,
    tags: &[String],
    adds: &[String],
) -> BridgeError {
    match error {
        HaexError::PasswordsForbidden => refused(permissions, write, tags, adds),
        HaexError::PasswordsNotFound => BridgeError::new(ExtensionErrorCode::NotFound, "not found"),
        HaexError::InvalidInput { reason }
        | HaexError::PasswordsConflict { reason }
        | HaexError::PasswordsReference { reason } => {
            BridgeError::new(ExtensionErrorCode::Validation, reason)
        }
        HaexError::PasswordsReferenceCycle { .. } => invalid("reference cycle"),
        _ => unavailable(),
    }
}

/// What every call needs: the service, the caller and its permissions.
struct Call {
    service: PasswordsService,
    caller: Caller,
    permissions: Vec<Permission>,
    grants: Vec<Grant>,
}

fn call(ctx: &CallContext) -> Result<Call, BridgeError> {
    let permissions = permissions(ctx)?;
    Ok(Call {
        service: PasswordsService::new(ctx.db.clone()),
        caller: Caller::Extension {
            id: ctx.session.extension_id.to_string(),
        },
        grants: grants_of(&permissions),
        permissions,
    })
}

/// `extension_password_list {type?}`: the entries in scope, without secrets (Z4). `type` is
/// `login` (the default), `pass` or `any` (spec 092, FR-027); a pass cannot be read, changed or
/// deleted from an extension, only listed.
pub fn list(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let kinds = match params.get("type").and_then(Value::as_str) {
        None | Some("login") => Kinds::Logins,
        Some("pass") => Kinds::Passes,
        Some("any") => Kinds::Any,
        Some(_) => return Err(invalid("type is login, pass or any")),
    };
    let c = call(ctx)?;
    let headers = block_on(c.service.list_headers_of(&c.caller, &c.grants, kinds))
        .map_err(|e| map_error(e, &c.permissions, false, &[], &[]))?;
    match headers {
        Headers::Items(items) => Ok(Value::Array(items.into_iter().map(summary).collect())),
        Headers::Agent(_) => Err(unavailable()),
    }
}

/// `extension_password_read {itemId}`: one entry with its secrets (Z5, Z13).
pub fn read(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let id = item_id(params)?;
    let c = call(ctx)?;
    block_on(c.service.read_secret_item(&c.caller, &c.grants, id))
        .map(full)
        .map_err(|e| map_error(e, &c.permissions, false, &[], &[]))
}

/// `extension_password_create {input}` → the new id (Z6).
pub fn create(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let input = input_of(params)?.into_create();
    let tags = input.tags.clone();
    let c = call(ctx)?;
    block_on(c.service.create_item(&c.caller, &c.grants, input, None))
        .map(Value::String)
        .map_err(|e| map_error(e, &c.permissions, true, &tags, &tags))
}

/// `extension_password_update {itemId, input}`: the SDK has no version token, so the entry is read
/// first, through the same checks (Z7, Z12); its token guards the write, and the patch is the
/// difference to what was read.
pub fn update(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let id = item_id(params)?;
    let input = input_of(params)?;
    let tags = input.tags.clone();
    let c = call(ctx)?;
    let seen = block_on(c.service.read_secret_item(&c.caller, &c.grants, id.clone()))
        .map_err(|e| map_error(e, &c.permissions, true, &tags, &[]))?;
    let adds: Vec<String> = tags
        .iter()
        .filter(|tag| !seen.tags.iter().any(|carried| fold(carried) == fold(tag)))
        .cloned()
        .collect();
    let patch = input.into_patch(&seen);
    let token = seen.updated_at.unwrap_or_default();
    block_on(
        c.service
            .update_item(&c.caller, &c.grants, id, token, patch),
    )
    .map(|_| Value::Null)
    .map_err(|e| map_error(e, &c.permissions, true, &tags, &adds))
}

/// `extension_password_delete {itemId}`: into the trash (Z8).
pub fn delete(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let id = item_id(params)?;
    let c = call(ctx)?;
    block_on(c.service.delete_item(&c.caller, &c.grants, id))
        .map(|()| Value::Null)
        .map_err(|e| map_error(e, &c.permissions, true, &[], &[]))
}

#[cfg(test)]
#[path = "passwords_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "passwords_denied_tests.rs"]
mod denied_tests;

#[cfg(test)]
#[path = "passwords_owner_tests.rs"]
mod owner_tests;

#[cfg(test)]
#[path = "passwords_pass_tests.rs"]
mod pass_tests;
