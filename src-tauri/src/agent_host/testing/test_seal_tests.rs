//! The test seal (tasks T010): the four properties the core relies on.

use super::*;

fn key(n: u8) -> PeerKey {
    PeerKey([n; 32])
}

const NOW: i64 = 1_000;

#[test]
fn what_is_sealed_to_a_party_opens_there_and_names_the_sender() {
    let (alice, bob) = (TestSeal::new(key(1)), TestSeal::new(key(2)));
    let sealed = alice
        .seal(&key(2), b"the answer is the main branch", NOW)
        .expect("seal");
    let opened = bob.open(&sealed).expect("open");
    assert_eq!(opened.from, key(1));
    assert_eq!(opened.plaintext, b"the answer is the main branch");
}

#[test]
fn the_sealed_bytes_do_not_contain_the_plaintext() {
    let alice = TestSeal::new(key(1));
    let plaintext = b"the answer is the main branch";
    let sealed = alice.seal(&key(2), plaintext, NOW).expect("seal");
    assert!(!sealed.windows(plaintext.len()).any(|w| w == plaintext));
    assert!(!sealed.windows(8).any(|w| w == &plaintext[..8]));
    // Another recipient gets other bytes.
    assert_ne!(sealed, alice.seal(&key(3), plaintext, NOW).expect("seal"));
}

#[test]
fn a_message_sealed_to_someone_else_does_not_open() {
    let (alice, carol) = (TestSeal::new(key(1)), TestSeal::new(key(3)));
    let sealed = alice.seal(&key(2), b"for bob", NOW).expect("seal");
    assert_eq!(carol.open(&sealed), Err(SealError::NotForMe));
    // The sender cannot open what it sealed to another either.
    assert_eq!(alice.open(&sealed), Err(SealError::NotForMe));
}

#[test]
fn any_changed_byte_makes_it_fail() {
    let (alice, bob) = (TestSeal::new(key(1)), TestSeal::new(key(2)));
    let sealed = alice
        .seal(&key(2), b"do not change a byte", NOW)
        .expect("seal");
    assert!(bob.open(&sealed).is_ok());
    for index in 0..sealed.len() {
        let mut changed = sealed.clone();
        changed[index] ^= 0x01;
        assert!(
            bob.open(&changed).is_err(),
            "byte {index} changed and it still opened"
        );
    }
}

#[test]
fn a_truncated_or_extended_message_is_damaged() {
    let (alice, bob) = (TestSeal::new(key(1)), TestSeal::new(key(2)));
    let sealed = alice.seal(&key(2), b"payload", NOW).expect("seal");
    assert_eq!(
        bob.open(&sealed[..sealed.len() - 1]),
        Err(SealError::Corrupt)
    );
    assert_eq!(bob.open(&sealed[..10]), Err(SealError::Corrupt));
    assert_eq!(bob.open(&[]), Err(SealError::Corrupt));
    let mut longer = sealed.clone();
    longer.push(0);
    assert!(bob.open(&longer).is_err());
}

#[test]
fn an_empty_plaintext_seals_and_opens() {
    let (alice, bob) = (TestSeal::new(key(1)), TestSeal::new(key(2)));
    let sealed = alice.seal(&key(2), b"", NOW).expect("seal");
    assert_eq!(sealed.len(), OVERHEAD);
    assert_eq!(bob.open(&sealed).expect("open").plaintext, b"");
}

#[test]
fn the_sealed_message_may_reach_the_limit_and_not_pass_it() {
    let alice = TestSeal::new(key(1));
    let fits = vec![7u8; MAX_SEALED_BYTES - OVERHEAD];
    assert_eq!(
        alice.seal(&key(2), &fits, NOW).expect("at the limit").len(),
        MAX_SEALED_BYTES
    );
    let too_big = vec![7u8; MAX_SEALED_BYTES - OVERHEAD + 1];
    assert_eq!(alice.seal(&key(2), &too_big, NOW), Err(SealError::TooLarge));
    let bob = TestSeal::new(key(2));
    let oversized_sealed = vec![0u8; MAX_SEALED_BYTES + 1];
    assert_eq!(bob.open(&oversized_sealed), Err(SealError::TooLarge));
}
