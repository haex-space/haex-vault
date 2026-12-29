//! The lists a caller may see: headers by type, the autofill shapes and the search of the agents.

use super::super::PasswordsService;
use super::{AutofillShape, Headers};
use crate::error::{HaexError, Result};
use crate::passwords::access::{authorize_list, Caller, Grant, ListView};
use crate::passwords::ids::fold_for_search;
use crate::passwords::items;
use crate::passwords::kind::Kinds;
use crate::passwords::model::AgentHeader;
use crate::passwords::references::contains_reference;
use crate::storage::query::Query;
use haex_crdt::rusqlite::params;
use std::collections::HashSet;

impl PasswordsService {
    /// The headers a caller may see (Z2, Z4): the built-in agent gets the narrow headers, everybody
    /// else the entries in its scope, never a secret and never an entry in the trash (the window
    /// reads the trash through [`Self::load_overview`]).
    pub async fn list_headers(&self, caller: &Caller, grants: &[Grant]) -> Result<Headers> {
        self.list_headers_of(caller, grants, Kinds::Logins).await
    }

    /// [`Self::list_headers`] for the asked types (spec 092): every reader that serves a credential
    /// asks for logins; the extension SDK may ask for passes.
    pub async fn list_headers_of(
        &self,
        caller: &Caller,
        grants: &[Grant],
        kinds: Kinds,
    ) -> Result<Headers> {
        let caller = caller.clone();
        let grants = grants.to_vec();
        self.db()
            .read(move |q| Ok(Self::headers_in(q, &caller, &grants, kinds)?))
            .await
    }

    pub(crate) fn headers_in(
        q: &mut impl Query,
        caller: &Caller,
        grants: &[Grant],
        kinds: Kinds,
    ) -> Result<Headers> {
        let view = authorize_list(caller, grants)?;
        Ok(match view {
            ListView::Agent => Headers::Agent(items::agent_headers(q, kinds)?),
            ListView::Items(scope) => {
                let mut headers = items::headers_in_scope_of(q, &scope, caller, kinds)?;
                // Spec 036, FR-047: a caller from outside never sees a placeholder in a
                // list; the field is empty (the single-entry read resolves it).
                if !matches!(caller, Caller::User) {
                    for header in &mut headers {
                        for field in [&mut header.username, &mut header.url] {
                            if field.as_deref().is_some_and(contains_reference) {
                                *field = None;
                            }
                        }
                    }
                }
                Headers::Items(headers)
            }
        })
    }
}

impl PasswordsService {
    /// The field names and aliases an agent can use for autofill. Only names and metadata are
    /// selected; field values remain unread until a particular entry is chosen.
    pub async fn list_autofill_shapes(
        &self,
        caller: &Caller,
        grants: &[Grant],
    ) -> Result<Vec<AutofillShape>> {
        let view = authorize_list(caller, grants)?;
        let caller = caller.clone();
        self.db()
            .read(move |q| {
                let headers = match &view {
                    ListView::Agent => items::headers_in_scope(
                        q,
                        &crate::passwords::access::Scope::All,
                        &Caller::BuiltinAgent,
                    )?,
                    ListView::Items(scope) => items::headers_in_scope(q, scope, &caller)?,
                };
                headers
                    .into_iter()
                    .map(|mut header| {
                        if !matches!(&caller, Caller::User)
                            && header.username.as_deref().is_some_and(contains_reference)
                        {
                            header.username = None;
                        }
                        let mut keys = q.query_map(
                            "SELECT key FROM haex_passwords_item_key_values \
                             WHERE item_id = ?1 AND key IS NOT NULL AND key <> '' \
                               AND value IS NOT NULL AND value <> '' ORDER BY rowid",
                            params![header.id],
                            |row| row.get::<_, String>(0),
                        )?;
                        keys.retain(|key| {
                            !matches!(key.as_str(), "username" | "password" | "otp")
                        });
                        if header.username.as_deref().is_some_and(|value| !value.is_empty()) {
                            keys.push("username".to_owned());
                        }
                        if header.has_password {
                            keys.push("password".to_owned());
                        }
                        if header.has_totp {
                            keys.push("otp".to_owned());
                        }
                        let aliases = q
                            .query_row(
                                "SELECT autofill_aliases FROM haex_passwords_item_details WHERE id = ?1",
                                params![header.id],
                                |row| row.get::<_, Option<String>>(0),
                            )?
                            .unwrap_or_default();
                        Ok(AutofillShape {
                            id: header.id,
                            title: header.title,
                            keys,
                            aliases,
                            has_totp: header.has_totp,
                        })
                    })
                    .collect()
            })
            .await
    }
}

impl PasswordsService {
    /// [`Self::agent_search_of`] for logins, the default of every caller (spec 092, FR-027a).
    pub async fn agent_search(
        &self,
        caller: &Caller,
        grants: &[Grant],
        query: Option<String>,
        tag: Option<String>,
        limit: Option<u32>,
    ) -> Result<Vec<AgentHeader>> {
        self.agent_search_of(caller, grants, query, tag, limit, Kinds::Logins)
            .await
    }
}

impl PasswordsService {
    /// The search of the agents (FR-027, action `passwords.items.search`): title, tag names and
    /// folder name of the entries outside the trash that match `query` (every word) and carry
    /// `tag`, at most `limit` (default 20, at most 50). The built-in agent searches every entry
    /// without a grant (Z2); an external agent (spec 021 US5) only the entries its read grants
    /// cover. Closed to the user and every other caller.
    pub async fn agent_search_of(
        &self,
        caller: &Caller,
        grants: &[Grant],
        query: Option<String>,
        tag: Option<String>,
        limit: Option<u32>,
        kinds: Kinds,
    ) -> Result<Vec<AgentHeader>> {
        let view = match (caller, authorize_list(caller, grants)?) {
            (Caller::BuiltinAgent | Caller::ExternalAgent { .. }, view) => view,
            _ => return Err(HaexError::PasswordsForbidden),
        };
        let limit = limit.unwrap_or(20).clamp(1, 50) as usize;
        let words: Vec<String> = query
            .as_deref()
            .map(fold_for_search)
            .map(|q| q.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default();
        let tag = tag
            .as_deref()
            .map(fold_for_search)
            .filter(|t| !t.is_empty());
        let caller = caller.clone();
        let all = self
            .db()
            .read(move |q| {
                let all = items::agent_headers(q, kinds)?;
                Ok(match view {
                    ListView::Agent => all,
                    ListView::Items(scope) => {
                        let visible: HashSet<String> =
                            items::headers_in_scope_of(q, &scope, &caller, kinds)?
                                .into_iter()
                                .map(|header| header.id)
                                .collect();
                        all.into_iter()
                            .filter(|header| visible.contains(&header.id))
                            .collect()
                    }
                })
            })
            .await?;
        Ok(all
            .into_iter()
            .filter(|header| {
                tag.as_ref().is_none_or(|wanted| {
                    header
                        .tags
                        .iter()
                        .any(|name| &fold_for_search(name) == wanted)
                })
            })
            .filter(|header| {
                let texts: Vec<String> = header
                    .title
                    .iter()
                    .chain(header.tags.iter())
                    .chain(header.folder.iter())
                    .map(|text| fold_for_search(text))
                    .collect();
                words
                    .iter()
                    .all(|word| texts.iter().any(|text| text.contains(word)))
            })
            .take(limit)
            .collect())
    }
}
