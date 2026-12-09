//! One-time password secrets, defaults for missing values and passkey listing.

use super::*;

#[test]
fn an_otp_secret_is_normalised_and_validated() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &ItemInput::default());
    let stamp = detail(&db, &id).header.updated_at.expect("stamp");
    let good = ItemPatch {
        otp_secret: Patch::Set("jbsw y3dp ehpk 3pxp".to_string()),
        ..ItemPatch::default()
    };
    let stamp = write(&db, |tx| items::update_item(tx, &id, &stamp, &good)).expect("good");
    assert_eq!(
        raw(
            &db,
            "SELECT otp_secret FROM haex_passwords_item_details WHERE id = ?1",
            &id
        )
        .as_deref(),
        Some("JBSWY3DPEHPK3PXP")
    );
    let bad = ItemPatch {
        otp_secret: Patch::Set("JBSWY3DPEHPK3PX!".to_string()),
        title: Patch::Set("must not be written".to_string()),
        ..ItemPatch::default()
    };
    let refused = write(&db, |tx| items::update_item(tx, &id, &stamp, &bad));
    assert!(matches!(
        refused,
        Err(HaexError::InvalidInput { reason }) if reason == "otpSecret"
    ));
    assert_eq!(detail(&db, &id).header.title, None, "nothing was written");
    // The same on create: an invalid secret is refused, nothing is stored.
    let created = write(&db, |tx| {
        items::create_item(
            tx,
            &ItemInput {
                otp_secret: Some("not base32 !".to_string()),
                ..ItemInput::default()
            },
            None,
        )
    });
    assert!(matches!(created, Err(HaexError::InvalidInput { .. })));
    let overview = read(&db, |q| items::load_overview(q)).expect("overview");
    assert_eq!(overview.headers.len(), 1);
}

#[test]
fn a_value_that_arrives_invalid_is_reported_and_can_be_fixed() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    // What a sync from another device or an import can bring.
    write(&db, |tx| {
        tx.execute(
            "UPDATE haex_passwords_item_details \
             SET otp_secret = 'not base32 !!', otp_digits = 0, otp_algorithm = 'MD5' WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    })
    .expect("simulate sync");
    let d = detail(&db, &id);
    assert_eq!(d.otp_state, OtpState::Invalid, "get_item does not fail");
    assert!(d.has_otp_secret);
    let code = read(&db, |q| otp_params_of(q, &id).map(|_| ()));
    assert!(matches!(code, Err(HaexError::InvalidInput { .. })));
    // An update that does not touch the TOTP is not blocked by it.
    let stamp = d.header.updated_at.expect("stamp");
    let rename = ItemPatch {
        title: Patch::Set("Still editable".to_string()),
        ..ItemPatch::default()
    };
    let stamp = write(&db, |tx| items::update_item(tx, &id, &stamp, &rename)).expect("rename");
    assert_eq!(
        detail(&db, &id).otp_state,
        OtpState::Invalid,
        "nothing changed silently"
    );
    // Replacing the secret fixes it.
    let fix = ItemPatch {
        otp_secret: Patch::Set("JBSWY3DPEHPK3PXP".to_string()),
        otp_digits: Patch::Set(6),
        otp_algorithm: Patch::Set("SHA1".to_string()),
        ..ItemPatch::default()
    };
    let stamp = write(&db, |tx| items::update_item(tx, &id, &stamp, &fix)).expect("fix");
    assert_eq!(detail(&db, &id).otp_state, OtpState::Valid);
    // Clearing works as well.
    let clear = ItemPatch {
        otp_secret: Patch::Clear,
        ..ItemPatch::default()
    };
    write(&db, |tx| items::update_item(tx, &id, &stamp, &clear)).expect("clear");
    let cleared = detail(&db, &id);
    assert_eq!(cleared.otp_state, OtpState::None);
    assert!(!cleared.header.has_totp);
}

#[test]
fn null_digits_period_and_algorithm_read_as_the_defaults() {
    let (_dir, db) = open_test_vault();
    let id = create(
        &db,
        &ItemInput {
            otp_secret: Some("JBSWY3DPEHPK3PXP".to_string()),
            ..ItemInput::default()
        },
    );
    write(&db, |tx| {
        tx.execute(
            "UPDATE haex_passwords_item_details \
             SET otp_digits = NULL, otp_period = NULL, otp_algorithm = NULL WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    })
    .expect("null the parameters");
    assert_eq!(detail(&db, &id).otp_state, OtpState::Valid);
    let params = read(&db, |q| otp_params_of(q, &id)).expect("params");
    assert_eq!((params.digits, params.period), (6, 30));
    assert_eq!(params.algorithm.as_str(), "SHA1");
}

#[test]
fn get_item_lists_passkeys_without_their_keys() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &ItemInput::default());
    write(&db, |tx| {
        tx.execute(
            "INSERT INTO haex_passwords_passkeys \
             (id, item_id, credential_id, relying_party_id, relying_party_name, user_name, \
              user_handle, private_key, public_key, algorithm, nickname) \
             VALUES ('pk1', ?1, 'Y3JlZA==', 'example.com', 'Example', 'alice', 'dXNlcg==', \
                     ?2, 'public', -7, 'Laptop')",
            params![id, format!("{MARKER}-private")],
        )?;
        Ok(())
    })
    .expect("passkey");
    let d = detail(&db, &id);
    assert_eq!(d.passkeys.len(), 1);
    assert_eq!(d.passkeys[0].relying_party_id, "example.com");
    assert_eq!(d.passkeys[0].nickname.as_deref(), Some("Laptop"));
    assert_eq!(d.header.passkey_count, 1);
    assert!(!serde_json::to_string(&d).expect("json").contains(MARKER));
}
