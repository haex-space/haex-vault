//! Builds the adapter for a provider's kind and credentials, and repairs legacy API-key rows whose stored base URL points at a known provider.

use super::delegate_credential;
use super::{map_adapter_error, OPENAI_COMPATIBLE};
use crate::adapters::anthropic::AnthropicAdapter;
use crate::adapters::cli_delegate::{CliDelegateAdapter, DelegateChatContext, DelegateVendor};
use crate::adapters::openai_compatible::OpenAiCompatibleAdapter;
use crate::adapters::ProviderAdapter;
use crate::cli_tools::runtime::{DelegateTools, RuntimeSource};
use crate::error::{HaexError, Result};
use crate::storage::providers::{self as storage, Provider, ProviderKind};
use crate::vault_gate::{ChildRegistry, VaultDb};

/// Repairs a legacy API-key row only when its stored base URL identifies the
/// Anthropic endpoint unambiguously. Other legacy rows stay unresolved and
/// are rejected by `build_adapter` instead of being guessed as Anthropic.
pub(crate) async fn repair_legacy_adapter(db: &VaultDb, provider: &Provider) -> Result<Provider> {
    if provider.adapter.is_some() {
        return Ok(provider.clone());
    }
    let Some(adapter) = legacy_adapter_for_url(provider.base_url.as_deref()) else {
        return Ok(provider.clone());
    };

    let provider_id = provider.id;
    db.write(move |tx| {
        storage::set_adapter(tx, provider_id, adapter)?;
        Ok(())
    })
    .await?;

    let mut repaired = provider.clone();
    repaired.adapter = Some(adapter.to_string());
    Ok(repaired)
}

pub(super) fn legacy_adapter_for_url(base_url: Option<&str>) -> Option<&'static str> {
    match base_url?.trim_end_matches('/') {
        "https://api.anthropic.com" | "http://api.anthropic.com" => Some("anthropic"),
        _ => None,
    }
}

/// Builds the right adapter for the provider's kind and credentials.
/// `Local` is rejected here — the chat path uses the local engine
/// directly; refresh only makes sense
/// for remote listings.
///
/// `delegate_chat_ctx` is only needed for a `cli_delegate` provider that
/// will actually run `stream_chat` (real chat use, not just
/// `list_models`) — pass `None` from a refresh-only call site such as
/// [`super::do_refresh_with`] (spec 007-cli-delegate data-model.md).
pub(crate) fn build_adapter(
    provider: &Provider,
    delegate_chat_ctx: Option<DelegateChatContext>,
) -> Result<Box<dyn ProviderAdapter>> {
    build_adapter_with_tools(provider, delegate_chat_ctx, None, None, None)
}

/// [`build_adapter`] for a refresh that has the tools and the database of the open vault but no
/// chat context: a `cli_delegate` adapter can then start its program to list models, with a
/// credential from the vault's password manager where its vendor keeps it there.
pub(crate) fn build_adapter_with_tools(
    provider: &Provider,
    delegate_chat_ctx: Option<DelegateChatContext>,
    tools: Option<DelegateTools>,
    database: Option<VaultDb>,
    children: Option<ChildRegistry>,
) -> Result<Box<dyn ProviderAdapter>> {
    match provider.kind {
        ProviderKind::ApiKey => {
            let base_url = provider
                .base_url
                .as_deref()
                .ok_or_else(|| HaexError::InvalidInput {
                    reason: "api_key provider is missing base_url".into(),
                })?;
            let key = provider
                .credentials
                .as_ref()
                .map(|credentials| {
                    std::str::from_utf8(credentials.as_slice())
                        .map(str::to_string)
                        .map_err(|e| HaexError::InvalidInput {
                            reason: format!("api_key credentials are not UTF-8: {e}"),
                        })
                })
                .transpose()?;
            let adapter: Box<dyn ProviderAdapter> = match provider.adapter.as_deref() {
                Some("anthropic") => {
                    let api_key = key.ok_or_else(|| HaexError::InvalidInput {
                        reason: "api_key provider is missing credentials".into(),
                    })?;
                    Box::new(
                        AnthropicAdapter::new(base_url.to_string(), api_key)
                            .map_err(map_adapter_error)?,
                    )
                }
                Some(OPENAI_COMPATIBLE) => Box::new(
                    OpenAiCompatibleAdapter::new(base_url.to_string(), key.unwrap_or_default())
                        .map_err(map_adapter_error)?,
                ),
                Some(other) => {
                    return Err(HaexError::InvalidInput {
                        reason: format!("unsupported provider adapter: {other}"),
                    });
                }
                None => {
                    return Err(HaexError::InvalidInput {
                        reason: "api_key provider is missing adapter".into(),
                    });
                }
            };
            Ok(adapter)
        }
        ProviderKind::CliDelegate => {
            let vendor = provider
                .adapter
                .as_deref()
                .and_then(DelegateVendor::parse)
                .ok_or_else(|| HaexError::InvalidInput {
                    reason: "cli_delegate provider has an invalid or missing adapter".into(),
                })?;
            // A vendor whose credential is an entry of the password manager has none in its row:
            // the adapter reads the entry from the open vault at each start (spec 096).
            let credentials = match provider.credentials.clone() {
                Some(credentials) => credentials,
                None if delegate_credential::lives_in_password_manager(vendor.as_str()) => {
                    Vec::new()
                }
                None => {
                    return Err(HaexError::InvalidInput {
                        reason: "cli_delegate provider is missing credentials".into(),
                    })
                }
            };
            // The tool is the vault's own installation, looked up at each start (spec 094); a
            // context without the vault's tools (a model refresh) never starts one.
            let runtime = match delegate_chat_ctx
                .as_ref()
                .and_then(|ctx| ctx.tools.clone())
                .or(tools)
            {
                Some(tools) => RuntimeSource::Vault {
                    tools,
                    vendor: vendor.as_str(),
                },
                None => RuntimeSource::Unwired {
                    vendor: vendor.as_str(),
                },
            };
            Ok(Box::new(
                CliDelegateAdapter::new(vendor, credentials, runtime, delegate_chat_ctx)
                    .for_provider(provider.id)
                    .with_database(database)
                    .with_optional_child_registry(children),
            ))
        }
        ProviderKind::Local => Err(HaexError::InvalidInput {
            reason: "refresh does not apply to local providers".into(),
        }),
    }
}
