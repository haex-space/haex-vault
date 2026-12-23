//! The CRDT signing provider backed by [`super::DeviceSigner`].

use std::cmp::Ordering;

use haex_crdt::{compare_hlc_strings, AuthorId, SignatureProvider, Verdict};
use serde_json::Value as JsonValue;

use super::{
    keys, parse_any_signature, preimage_hlc, signing, DeviceSigner, Signer,
    ADDED_COLUMN_BASELINE_HLC, FORMAT_V1, FORMAT_V2, SIGNATURE_LEN,
};
use crate::sync::signing::Domain;

impl SignatureProvider for DeviceSigner {
    fn sign_column(&self, preimage: &[u8]) -> haex_crdt::Result<Vec<u8>> {
        let state = self.read().map_err(super::poisoned_sync_error)?;
        let own = state.own.as_ref().ok_or_else(|| {
            haex_crdt::Error::consumer("sync: the device key is not loaded, nothing can be signed")
        })?;
        let device = state.device.ok_or_else(|| {
            haex_crdt::Error::consumer(
                "sync: the device identity is not loaded, nothing can be signed",
            )
        })?;
        let hlc = preimage_hlc(preimage).ok_or_else(|| {
            haex_crdt::Error::consumer("sync: the column to sign carries no timestamp")
        })?;
        let origin = crate::sync::progress::origin_of(hlc).ok_or_else(|| {
            haex_crdt::Error::consumer(
                "sync: the column HLC has no device origin, nothing can be signed",
            )
        })?;
        let foreign = origin != device;
        let authored = hlc != ADDED_COLUMN_BASELINE_HLC;
        let own_trust = state.signers.get(&own.pubkey);
        if matches!(own_trust, Some(Signer::Removed { limit_hlc }) if compare_hlc_strings(hlc, limit_hlc) == Ordering::Greater)
        {
            return Err(haex_crdt::Error::consumer(
                "sync: the removed device is past its signing limit",
            ));
        }
        if foreign && authored {
            match state.signers.for_device_uuid(origin) {
                Some(Signer::Removed { limit_hlc })
                    if compare_hlc_strings(hlc, limit_hlc) == Ordering::Greater =>
                {
                    return Err(haex_crdt::Error::consumer(
                        "sync: the column author is past its removal limit",
                    ));
                }
                Some(_) => {}
                // A legacy store may have values from another device but no valid device list
                // yet. Let the one-time signature upgrade finish; verification still holds this
                // attestation as UnknownSigner until a valid list names the original author.
                None if !state.has_effective_list => {}
                None => {
                    return Err(haex_crdt::Error::consumer(
                        "sync: the column author is not on the effective device list",
                    ));
                }
            }
        }
        let (format, domain) = if foreign {
            (FORMAT_V2, Domain::ColumnAttestation)
        } else {
            (FORMAT_V1, Domain::Column)
        };
        let signature =
            signing::sign(domain, preimage, &own.secret).map_err(haex_crdt::Error::consumer)?;
        let mut bytes = Vec::with_capacity(SIGNATURE_LEN);
        bytes.push(format);
        bytes.extend_from_slice(&own.pubkey);
        bytes.extend_from_slice(&signature);
        Ok(bytes)
    }

    fn verify_column(&self, preimage: &[u8], sig: &JsonValue) -> Verdict {
        let Ok(state) = self.read() else {
            // UnknownSigner is held by haex-crdt and retried once the signer state is available.
            // During the one-time repair pass, an Invalid result forces sign_column to fail on
            // the same poisoned state, so the CRDT pass cannot record itself complete.
            return if self.repair_active.load(std::sync::atomic::Ordering::SeqCst) {
                Verdict::Invalid
            } else {
                Verdict::UnknownSigner
            };
        };
        let invalid = || {
            if state.repair_legacy_claims_only {
                Verdict::UnknownSigner
            } else {
                Verdict::Invalid
            }
        };
        let Some((format, pubkey, signature)) = sig.as_str().and_then(parse_any_signature) else {
            return invalid();
        };
        let Some(signer) = state.signers.get(&pubkey) else {
            return Verdict::UnknownSigner;
        };
        let Some(device_uuid) = state.signers.device_uuid(&pubkey) else {
            return invalid();
        };
        let Some(hlc) = preimage_hlc(preimage) else {
            return invalid();
        };
        let Some(origin) = crate::sync::progress::origin_of(hlc) else {
            return invalid();
        };
        let own_pubkey = state.own.as_ref().map(|own| own.pubkey);
        if state.repair_legacy_claims_only
            && format == FORMAT_V1
            && own_pubkey == Some(pubkey)
            && origin != device_uuid
            && signing::verify(Domain::Column, preimage, &signature, &pubkey).is_ok()
        {
            return Verdict::Invalid;
        }
        let domain = if format == FORMAT_V2 {
            // A removed device never vouches: the timestamp is the author's and says nothing
            // about when the removed device signed. The author cannot vouch for itself.
            if !matches!(signer, Signer::Trusted) || origin == device_uuid {
                return invalid();
            }
            if hlc != ADDED_COLUMN_BASELINE_HLC {
                let Some(author) = state.signers.for_device_uuid(origin) else {
                    return Verdict::UnknownSigner;
                };
                if matches!(author, Signer::Removed { limit_hlc } if compare_hlc_strings(hlc, limit_hlc) == Ordering::Greater)
                {
                    return invalid();
                }
            }
            Domain::ColumnAttestation
        } else {
            if origin != device_uuid {
                return invalid();
            }
            match signer {
                Signer::Trusted => {}
                Signer::Removed { limit_hlc }
                    if compare_hlc_strings(hlc, limit_hlc) != Ordering::Greater => {}
                Signer::Removed { .. } => return invalid(),
            }
            Domain::Column
        };
        match signing::verify(domain, preimage, &signature, &pubkey) {
            Ok(()) => Verdict::Valid,
            Err(_) => invalid(),
        }
    }

    fn author_id(&self) -> AuthorId {
        self.read()
            .ok()
            .and_then(|state| {
                state
                    .own
                    .as_ref()
                    .map(|own| AuthorId(keys::hex(&own.pubkey)))
            })
            .unwrap_or_else(AuthorId::anonymous)
    }
}
