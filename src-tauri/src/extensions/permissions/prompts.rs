//! Asking the user at run time (US3, T065, T066, contracts/permissions.md §Anfrage zur Laufzeit).
//!
//! A call that needs a permission answers 1004 (the vault-sdk waits for
//! `extension:permission-resolved` and repeats). haex-vault's window gets one
//! `extension-permission-request` per open question: identical questions of several frames are
//! merged, and a question disappears when all frames that wait for it are closed. The SDK waits
//! for the target its 1004 named, which for a shell program is the name the extension gave, not
//! the canonical path asked about; each such name hears the decision. The decision is
//! remembered in `extension_permissions`, or held in memory until the process ends (ADR-0003); a
//! held answer about an encrypted folder only until a frame of the extension is unloaded or
//! reloaded (spec 048 FR-036, [`PermissionState::frame_ended`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use super::{Permission, PermissionKind, PermissionStatus, VAULT_WIDE};
use crate::consent::OpenTicket;
use crate::extensions::protocol::token;
use crate::locks::lock_or_recover;
use crate::model_jobs::destinations::{ExtensionModelDestination, ExtensionModelTransfer};
use crate::model_jobs::grants::ExtensionModelChoice;

/// One open question, as haex-vault's window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct PermissionRequestEvent {
    pub request_id: String,
    pub extension_id: String,
    pub display_name: String,
    pub kind: String,
    pub action: String,
    pub target: String,
    /// The manifest declares this permission.
    pub declared: bool,
    /// Remembered for this device only (shell); every other kind for every own device.
    pub device_scoped: bool,
    /// For `web`: the class of a target that is not public, `loopback` (a program on this
    /// device) or `localNetwork` (a device in the own network), and whether it names every port.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address_class: Option<String>,
    pub all_ports: bool,
    /// A `database` target of an extension that is not installed: only "Verweigern" is offered.
    pub target_missing: bool,
    /// Raised while the agent called a tool of the extension (spec 018, research R11): the
    /// question says so; it is still checked against the extension's own permissions.
    pub by_agent: bool,
    /// For `encryptedFolder`: the storage and the decrypted folder name the question names (spec
    /// 048 FR-036); the extension never gets them.
    // Inline: the scripts' type check reads this binding without its siblings.
    #[ts(optional, inline)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_folder: Option<FolderNames>,
    /// For `model` (spec 055): the models of the vault that fit the job, the proposed one
    /// (`target`) first. The user picks one and the effort it is used with.
    #[ts(optional, inline)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<ExtensionModelChoice>>,
    /// For `model`: the name of the extension's default model, which cannot take the job; the
    /// question says so and offers to make the picked model the new default. Absent when the
    /// extension has no default.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    /// For `modelDestination` (spec 055 US4): the provider the data would go to, with its host
    /// and place, and what the step would send.
    #[ts(optional, inline)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<ExtensionModelDestination>,
    #[ts(optional, inline)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer: Option<ExtensionModelTransfer>,
}

/// What a question about an encrypted folder names for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct FolderNames {
    pub storage_name: String,
    pub folder_name: String,
    /// The folder lies on this device, not in a cloud storage (spec 048 US7).
    pub on_device: bool,
}

/// The answer of haex-vault's window (`extension_permission_resolve`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum PermissionDecision {
    Allow,
    Deny,
}

/// The identity of a question: who asks for what.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Question {
    pub extension_id: Uuid,
    pub kind: PermissionKind,
    pub action: String,
    pub target: String,
}

/// A decision held in memory, in the text form the rows use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldDecision {
    pub kind: PermissionKind,
    pub action: String,
    pub target: String,
    pub status: PermissionStatus,
}

impl HeldDecision {
    /// As a permission for decisions; one haex-vault cannot read is absent (FR-022).
    pub fn permission(&self) -> Option<Permission> {
        Permission::from_row(
            self.kind.as_str(),
            &self.action,
            &self.target,
            self.status.as_str(),
            VAULT_WIDE,
        )
    }
}

struct Pending {
    question: Question,
    /// Some permission prompts carry request-specific facts that must be shown before the user
    /// consents. Those facts are part of the pending-question identity, but not of the permission
    /// that is held after answering.
    context: Option<String>,
    frames: HashSet<String>,
    told: BTreeSet<String>,
    /// Its entry in the consent register, which closes with it.
    question_ticket: Option<OpenTicket>,
}

/// An open question taken out to be answered.
pub struct Asked {
    pub question: Question,
    /// The targets the waiting calls were told (`details.target` of their 1004).
    pub told: BTreeSet<String>,
}

/// Open questions and the decisions held in memory.
#[derive(Default)]
pub struct PermissionState {
    pending: Mutex<HashMap<String, Pending>>,
    /// Decisions without "remember", per extension; they end with the vault session, which a close
    /// ends together with the process (spec 013).
    temporary: Mutex<HashMap<Uuid, Vec<HeldDecision>>>,
    /// Set when the vault closes.
    closed: AtomicBool,
}

/// Names one open question remembers it was told under. An extension can name one program in
/// endless spellings (`/usr/bin//bash`, `/usr/./bin/bash`, ...); further names are not remembered,
/// so their calls hear no decision and stay waiting until the question is asked again.
pub const MAX_TOLD: usize = 32;

impl PermissionState {
    /// Registers that `frame` waits for `question`, told as `told`. Returns the request id and
    /// whether the question is new (only then haex-vault's window is told).
    pub fn ask(&self, question: Question, frame: &str, told: &str) -> (String, bool) {
        self.ask_with_context(question, frame, told, None)
    }

    /// Registers a question with optional request-specific context. Questions with different
    /// context are not merged, even when they result in the same stored permission.
    pub fn ask_with_context(
        &self,
        question: Question,
        frame: &str,
        told: &str,
        context: Option<&str>,
    ) -> (String, bool) {
        let mut pending = lock_or_recover(&self.pending);
        if let Some((id, open)) = pending
            .iter_mut()
            .find(|(_, p)| p.question == question && p.context.as_deref() == context)
        {
            open.frames.insert(frame.to_owned());
            if open.told.len() < MAX_TOLD {
                open.told.insert(told.to_owned());
            }
            return (id.clone(), false);
        }
        let id = token::mint();
        pending.insert(
            id.clone(),
            Pending {
                question,
                context: context.map(str::to_owned),
                frames: HashSet::from([frame.to_owned()]),
                told: BTreeSet::from([told.to_owned()]),
                question_ticket: None,
            },
        );
        (id, true)
    }

    /// Keeps the register's entry of an open question; one that is gone closes it at once.
    pub fn attach(&self, request_id: &str, ticket: OpenTicket) {
        let mut pending = lock_or_recover(&self.pending);
        if self.closed.load(Ordering::Relaxed) {
            return;
        }
        if let Some(open) = pending.get_mut(request_id) {
            open.question_ticket = Some(ticket);
        }
    }

    /// The vault closes: the questions go, and with them the database their register entries hold,
    /// which the drain waits for.
    pub fn close(&self) {
        let mut pending = lock_or_recover(&self.pending);
        self.closed.store(true, Ordering::Relaxed);
        pending.clear();
    }

    pub fn is_open(&self, request_id: &str) -> bool {
        lock_or_recover(&self.pending).contains_key(request_id)
    }

    /// Takes an open question out to answer it.
    pub fn take(&self, request_id: &str) -> Option<Asked> {
        lock_or_recover(&self.pending)
            .remove(request_id)
            .map(|p| Asked {
                question: p.question,
                told: p.told,
            })
    }

    /// A frame closed: questions nobody waits for any more disappear. Returns their ids.
    pub fn frame_closed(&self, frame: &str) -> Vec<String> {
        let mut pending = lock_or_recover(&self.pending);
        for open in pending.values_mut() {
            open.frames.remove(frame);
        }
        let gone: Vec<String> = pending
            .iter()
            .filter(|(_, p)| p.frames.is_empty())
            .map(|(id, _)| id.clone())
            .collect();
        for id in &gone {
            pending.remove(id);
        }
        gone
    }

    /// Holds a decision until the vault closes (the close ends the process, spec 013).
    pub fn hold(&self, question: &Question, status: PermissionStatus) {
        let mut temporary = lock_or_recover(&self.temporary);
        let list = temporary.entry(question.extension_id).or_default();
        list.retain(|d| {
            !(d.kind == question.kind && d.action == question.action && d.target == question.target)
        });
        list.push(HeldDecision {
            kind: question.kind,
            action: question.action.clone(),
            target: question.target.clone(),
            status,
        });
    }

    /// The decisions held for an extension, of one kind, as permissions.
    pub fn temporary(&self, extension_id: Uuid, kind: PermissionKind) -> Vec<Permission> {
        lock_or_recover(&self.temporary)
            .get(&extension_id)
            .map(|list| {
                list.iter()
                    .filter(|d| d.kind == kind)
                    .filter_map(HeldDecision::permission)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every decision held for an extension (settings view).
    pub fn held(&self, extension_id: Uuid) -> Vec<HeldDecision> {
        lock_or_recover(&self.temporary)
            .get(&extension_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Extensions with a session-held decision of `kind`, including ones without open resources.
    pub fn held_extensions(&self, kind: PermissionKind) -> BTreeSet<Uuid> {
        lock_or_recover(&self.temporary)
            .iter()
            .filter(|(_, decisions)| decisions.iter().any(|decision| decision.kind == kind))
            .map(|(extension_id, _)| *extension_id)
            .collect()
    }

    /// Drops every decision held for an extension: it was unloaded or removed, and its id comes
    /// back when the same key and name are loaded or installed again.
    pub fn forget_extension(&self, extension_id: Uuid) {
        lock_or_recover(&self.temporary).remove(&extension_id);
    }

    /// A frame of `extension_id` was unloaded or loaded a new page: its held answers about
    /// encrypted folders end with it (spec 048 FR-036); the vault's lock ends the process and with
    /// it every held answer.
    pub fn frame_ended(&self, extension_id: Uuid) {
        if let Some(list) = lock_or_recover(&self.temporary).get_mut(&extension_id) {
            list.retain(|d| d.kind != PermissionKind::EncryptedFolder);
        }
    }

    /// Removes one held decision (settings: "Entfernen").
    pub fn forget(&self, extension_id: Uuid, kind: PermissionKind, action: &str, target: &str) {
        if let Some(list) = lock_or_recover(&self.temporary).get_mut(&extension_id) {
            list.retain(|d| !(d.kind == kind && d.action == action && d.target == target));
        }
    }
}

#[cfg(test)]
#[path = "prompts_tests.rs"]
mod tests;
