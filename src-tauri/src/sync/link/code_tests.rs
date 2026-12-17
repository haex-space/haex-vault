use super::*;

fn transcript() -> Transcript {
    Transcript {
        nonce_h: [1; 32],
        nonce_n: [2; 32],
        endpoint_h: [3; 32],
        endpoint_n: [4; 32],
        device_h: [5; 32],
        device_n: [6; 32],
    }
}

#[test]
fn a_code_is_26_characters_in_groups_of_four() {
    let code = LinkCode::generate().display();

    assert_eq!(code.replace('-', "").len(), 26);
    let groups: Vec<&str> = code.split('-').collect();
    assert_eq!(groups.len(), 7);
    assert!(groups[..6].iter().all(|g| g.len() == 4));
    assert_eq!(groups[6].len(), 2);
    assert!(code
        .chars()
        .all(|c| c == '-' || c.is_ascii_uppercase() || ('2'..='7').contains(&c)));
}

#[test]
fn a_shown_code_parses_back_to_the_same_code() {
    for _ in 0..50 {
        let code = LinkCode::generate();
        let shown = code.display();
        let parsed = LinkCode::parse(&shown).expect("parses");
        assert_eq!(parsed.0.as_slice(), code.0.as_slice());
        assert_eq!(parsed.display(), shown);
    }
}

#[test]
fn a_typed_code_is_forgiving_about_case_spaces_and_dashes() {
    let code = LinkCode::generate();
    let shown = code.display();
    let sloppy = shown.replace('-', " ").to_lowercase();

    assert_eq!(
        LinkCode::parse(&sloppy).expect("parses").0.as_slice(),
        code.0.as_slice()
    );
    assert_eq!(
        LinkCode::parse(&shown.replace('-', ""))
            .expect("parses")
            .0
            .as_slice(),
        code.0.as_slice()
    );
}

#[test]
fn text_that_is_no_code_is_refused() {
    assert_eq!(LinkCode::parse("").err(), Some(CodeError::Length));
    assert_eq!(LinkCode::parse("ABCD-EFGH").err(), Some(CodeError::Length));
    let too_long = format!("{}A", LinkCode::generate().display());
    assert_eq!(LinkCode::parse(&too_long).err(), Some(CodeError::Length));
    // `1`, `8`, `0` and `9` are not in the alphabet.
    let bad = "1".repeat(26);
    assert_eq!(LinkCode::parse(&bad).err(), Some(CodeError::Character));
}

#[test]
fn a_last_character_with_stray_bits_is_no_code_this_device_showed() {
    // 26 × 5 = 130 bits carry 128: the last character only uses 3 bits.
    let shown = LinkCode::generate().display().replace('-', "");
    let last = shown.chars().last().expect("a character");
    let index = ALPHABET
        .iter()
        .position(|a| *a as char == last)
        .expect("in alphabet");
    let stray = ALPHABET[index ^ 1] as char;
    let altered = format!("{}{stray}", &shown[..25]);

    assert_eq!(LinkCode::parse(&altered).err(), Some(CodeError::Character));
}

#[test]
fn each_purpose_derives_its_own_key() {
    let code = LinkCode::generate();
    let other = LinkCode::generate();

    let (secret, public) = code.rendezvous_keys().expect("keys");
    let (_, other_public) = other.rendezvous_keys().expect("keys");
    assert_eq!(
        code.rendezvous_keys().expect("keys").1,
        public,
        "deterministic"
    );
    assert_ne!(public, other_public);
    assert_ne!(
        secret.to_secret_bytes(),
        code.expand(None, b"haex/link/proof/v1").as_slice()
    );
}

#[test]
fn a_proof_holds_only_for_its_role_and_its_transcript() {
    let code = LinkCode::generate();
    let t = transcript();
    let mac_h = code.proof(Role::Host, &t);

    assert!(code.verify_proof(Role::Host, &t, &mac_h));
    assert!(
        !code.verify_proof(Role::Joiner, &t, &mac_h),
        "a proof cannot be replayed as the other side's"
    );
    let mut other = t.clone();
    other.endpoint_n = [9; 32];
    assert!(!code.verify_proof(Role::Host, &other, &mac_h));
    assert!(!LinkCode::generate().verify_proof(Role::Host, &t, &mac_h));
    assert!(!code.verify_proof(Role::Host, &t, &mac_h[..31]));
}

#[test]
fn the_session_secret_depends_on_the_code_and_both_nonces() {
    let code = LinkCode::generate();
    let secret = code.session_secret(&[1; 32], &[2; 32]);

    assert_eq!(
        secret.as_slice(),
        code.session_secret(&[1; 32], &[2; 32]).as_slice()
    );
    assert_ne!(
        secret.as_slice(),
        code.session_secret(&[1; 32], &[3; 32]).as_slice()
    );
    assert_ne!(
        secret.as_slice(),
        code.session_secret(&[9; 32], &[2; 32]).as_slice()
    );
    assert_ne!(
        secret.as_slice(),
        LinkCode::generate()
            .session_secret(&[1; 32], &[2; 32])
            .as_slice()
    );
}

#[test]
fn a_resume_proof_holds_only_for_its_link_and_state() {
    let secret = [7u8; 32];
    let link = [1u8; 32];
    let mac = resume_mac(&secret, &link, "awaiting_publication");

    assert!(verify_resume_mac(
        &secret,
        &link,
        "awaiting_publication",
        &mac
    ));
    assert!(!verify_resume_mac(&secret, &link, "transferring", &mac));
    assert!(!verify_resume_mac(
        &secret,
        &[2; 32],
        "awaiting_publication",
        &mac
    ));
    assert!(!verify_resume_mac(
        &[8; 32],
        &link,
        "awaiting_publication",
        &mac
    ));
}

#[test]
fn the_code_never_shows_in_debug_output() {
    let code = LinkCode::generate();
    let debug = format!("{code:?}");

    assert!(!debug.contains(&code.display().replace('-', "")));
    assert!(!debug.contains(&crate::sync::keys::hex(code.0.as_slice())));
}

// --- Continuing a paused link (spec 106, contracts/wire.md `haex-link-resume/2`) ---

fn hello() -> ResumeHello {
    ResumeHello {
        link_id: [1; 32],
        nonce_n: [2; 32],
        endpoint_n: [3; 32],
        endpoint_h: [4; 32],
        vector_hash: [5; 32],
        schema: crate::sync::handshake::local_schema(),
    }
}

fn accept() -> ResumeAccept {
    ResumeAccept {
        link_id: [1; 32],
        nonce_n: [2; 32],
        nonce_h: [6; 32],
        endpoint_n: [3; 32],
        endpoint_h: [4; 32],
        total_remaining: 1_000,
        schema: crate::sync::handshake::local_schema(),
    }
}

#[test]
fn the_new_devices_resume_mac_checks_under_its_secret_and_fields() {
    let secret = [7u8; 32];
    let mac = resume_mac_new(&secret, &hello());

    assert!(verify_resume_mac_new(&secret, &hello(), &mac));
    assert!(!verify_resume_mac_new(&[8; 32], &hello(), &mac), "secret");
    for changed in [
        ResumeHello {
            link_id: [9; 32],
            ..hello()
        },
        ResumeHello {
            nonce_n: [9; 32],
            ..hello()
        },
        ResumeHello {
            endpoint_n: [9; 32],
            ..hello()
        },
        ResumeHello {
            endpoint_h: [9; 32],
            ..hello()
        },
        ResumeHello {
            vector_hash: [9; 32],
            ..hello()
        },
    ] {
        assert!(
            !verify_resume_mac_new(&secret, &changed, &mac),
            "{changed:?}"
        );
    }
}

#[test]
fn the_main_devices_resume_mac_checks_under_its_secret_and_fields() {
    let secret = [7u8; 32];
    let mac = resume_mac_host(&secret, &accept());

    assert!(verify_resume_mac_host(&secret, &accept(), &mac));
    assert!(!verify_resume_mac_host(&[8; 32], &accept(), &mac), "secret");
    for changed in [
        ResumeAccept {
            link_id: [9; 32],
            ..accept()
        },
        ResumeAccept {
            nonce_n: [9; 32],
            ..accept()
        },
        ResumeAccept {
            nonce_h: [9; 32],
            ..accept()
        },
        ResumeAccept {
            endpoint_n: [9; 32],
            ..accept()
        },
        ResumeAccept {
            endpoint_h: [9; 32],
            ..accept()
        },
        ResumeAccept {
            total_remaining: 1_001,
            ..accept()
        },
    ] {
        assert!(
            !verify_resume_mac_host(&secret, &changed, &mac),
            "{changed:?}"
        );
    }
}

#[test]
fn the_two_roles_cannot_stand_in_for_each_other() {
    let secret = [7u8; 32];
    // The same bytes in both roles' places: only the role letter keeps the MACs apart.
    let hello = ResumeHello {
        link_id: [1; 32],
        nonce_n: [2; 32],
        endpoint_n: [3; 32],
        endpoint_h: [4; 32],
        vector_hash: [0; 32],
        schema: crate::sync::handshake::local_schema(),
    };
    let accept = ResumeAccept {
        link_id: [1; 32],
        nonce_n: [2; 32],
        nonce_h: [0; 32],
        endpoint_n: [3; 32],
        endpoint_h: [4; 32],
        total_remaining: 0,
        schema: crate::sync::handshake::local_schema(),
    };

    let from_new = resume_mac_new(&secret, &hello);
    let from_host = resume_mac_host(&secret, &accept);

    assert_ne!(from_new, from_host);
    assert!(!verify_resume_mac_host(&secret, &accept, &from_new));
    assert!(!verify_resume_mac_new(&secret, &hello, &from_host));
}

#[test]
fn two_attempts_with_fresh_nonces_give_different_macs() {
    let secret = [7u8; 32];
    let first = resume_mac_new(&secret, &hello());
    let second = resume_mac_new(
        &secret,
        &ResumeHello {
            nonce_n: [10; 32],
            ..hello()
        },
    );

    assert_ne!(first, second, "a recorded hello does not work again");
}

#[test]
fn a_mac_of_the_wrong_length_does_not_check() {
    let secret = [7u8; 32];
    let mac = resume_mac_new(&secret, &hello());

    assert!(!verify_resume_mac_new(&secret, &hello(), &mac[..31]));
    assert!(!verify_resume_mac_host(&secret, &accept(), &[]));
}

#[test]
fn the_hash_of_a_vector_depends_on_its_content_only() {
    use crate::sync::progress::Vector;
    let a = uuid::Uuid::from_bytes([1; 16]);
    let b = uuid::Uuid::from_bytes([2; 16]);
    let one: Vector = [(a, "x".to_string()), (b, "y".to_string())].into();
    let same: Vector = [(b, "y".to_string()), (a, "x".to_string())].into();
    let other: Vector = [(a, "x".to_string()), (b, "z".to_string())].into();

    assert_eq!(vector_hash(&one), vector_hash(&same));
    assert_ne!(vector_hash(&one), vector_hash(&other));
    assert_ne!(vector_hash(&one), vector_hash(&Vector::new()));
}
