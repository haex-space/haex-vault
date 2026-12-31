//! The folder and file pickers an extension may ask for.

use super::super::folder_requests::Purpose;
use super::super::{resolve, touches_denied, Access, Reach};
use super::{classify, remembered, text, Chosen, DialogRequest};
use crate::extensions::bridge::blocking::user_wait;
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::BridgeError;
use serde_json::{json, Value};

/// `{title?, defaultPath?}` → the chosen folder or `null`; this frame may read in it.
pub fn select_folder(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    BridgeError::unless(crate::platform::capabilities().folder_pick)?;
    let environment = ctx.host.fs.environment()?;
    let request = DialogRequest {
        title: text(params, "title"),
        default_path: remembered::start_folder(ctx, &environment, text(params, "defaultPath")),
        asker: Some(remembered::asker(ctx)),
        purpose: Purpose::Read,
        ..DialogRequest::default()
    };
    let Some(chosen) = user_wait(|| environment.dialogs.pick_folder(request)) else {
        return Ok(Value::Null);
    };
    let path = resolve(&chosen.to_string_lossy())?;
    if touches_denied(&environment, &path, Reach::Tree) {
        return Err(super::super::protected());
    }
    ctx.host
        .fs
        .grant(&ctx.session.frame, path.clone(), Access::Read, Reach::Tree);
    remembered::remember(ctx, &path);
    Ok(json!(path.to_string_lossy()))
}

/// `{title?, defaultPath?, filters?: [[name, [extensions]]], multiple?}` → the chosen files or
/// `null`; this frame may read them.
pub fn select_file(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let environment = ctx.host.fs.environment()?;
    let filters = params
        .get("filters")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|f| {
                    let pair = f.as_array()?;
                    let name = pair.first()?.as_str()?.to_owned();
                    let extensions = pair
                        .get(1)?
                        .as_array()?
                        .iter()
                        .filter_map(|e| e.as_str().map(str::to_owned))
                        .collect();
                    Some((name, extensions))
                })
                .collect()
        })
        .unwrap_or_default();
    let request = DialogRequest {
        title: text(params, "title"),
        default_path: text(params, "defaultPath"),
        filters,
        multiple: params.get("multiple").and_then(Value::as_bool) == Some(true),
        ..DialogRequest::default()
    };
    let Some(chosen) = user_wait(|| environment.dialogs.pick_files(request)) else {
        return Ok(Value::Null);
    };
    let mut paths = Vec::with_capacity(chosen.len());
    for file in chosen {
        let file = match classify(&environment, file)? {
            Chosen::Path(path) => path,
            Chosen::Document(file) => {
                ctx.host
                    .fs
                    .grant_document(&ctx.session.frame, file.clone(), Access::Read);
                paths.push(file.0);
                continue;
            }
        };
        let path = resolve(&file.to_string_lossy())?;
        if touches_denied(&environment, &path, Reach::Path) {
            return Err(super::super::protected());
        }
        ctx.host
            .fs
            .grant(&ctx.session.frame, path.clone(), Access::Read, Reach::Path);
        paths.push(path.to_string_lossy().into_owned());
    }
    Ok(json!(paths))
}
