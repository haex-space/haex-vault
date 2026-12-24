//! The text limits and the preview of a long text (spec 072 FR-012, research R2).

use super::*;

#[test]
fn a_text_up_to_the_bound_is_accepted_and_one_more_character_is_not() {
    let at_bound = "ä".repeat(MAX_TEXT_CHARS);
    assert_eq!(
        checked_text(&at_bound).expect("at the bound").len(),
        2 * MAX_TEXT_CHARS
    );

    let error = checked_text(&format!("{at_bound}ä")).expect_err("one over");
    assert!(error.to_string().contains("chat.error.tooLong"), "{error}");
}

#[test]
fn the_bound_counts_characters_not_bytes() {
    // 250,001 characters of 4 bytes are over a million bytes but under a million characters.
    let text = "😀".repeat(250_001);
    assert!(text.len() > MAX_TEXT_CHARS);
    assert!(checked_text(&text).is_ok());
}

#[test]
fn an_empty_text_is_refused() {
    assert!(checked_text("  \n ").is_err());
}

#[test]
fn a_short_text_is_its_own_preview() {
    assert_eq!(
        preview("  Kommst du heute Abend?  "),
        "Kommst du heute Abend?"
    );
    let exact = "a".repeat(PREVIEW_CHARS);
    assert_eq!(preview(&exact), exact);
}

#[test]
fn a_long_text_is_cut_at_a_word_boundary_within_the_limit() {
    let text = "wort ".repeat(1_000);
    let preview = preview(&text);
    assert!(
        preview.chars().count() <= PREVIEW_CHARS,
        "{}",
        preview.chars().count()
    );
    assert!(
        preview.ends_with("wort…"),
        "ends at a whole word: {preview:?}"
    );
    assert!(text.starts_with(preview.trim_end_matches('…')));
}

#[test]
fn a_long_text_without_spaces_is_cut_at_the_limit() {
    let text = "x".repeat(PREVIEW_CHARS + 50);
    let preview = preview(&text);
    assert_eq!(preview.chars().count(), PREVIEW_CHARS);
    assert!(preview.ends_with('…'));
}

#[test]
fn the_preview_never_cuts_inside_a_character() {
    let text = "ä😀".repeat(PREVIEW_CHARS);
    let preview = preview(&text);
    assert_eq!(preview.chars().count(), PREVIEW_CHARS);
    assert!(text.starts_with(preview.trim_end_matches('…')));
}

#[test]
fn the_inline_marker_is_left_out_when_false_and_read_when_absent() {
    let file = |inline: bool| FileAttachment {
        name: MESSAGE_FILE_NAME.into(),
        mime: MESSAGE_MIME.into(),
        size: 5,
        sha256: "aa".into(),
        blossom: BlobRef {
            url: "https://b/aa".into(),
            sha256: "bb".into(),
            key: "cc".into(),
        },
        inline,
    };
    let plain = serde_json::to_string(&file(false)).expect("json");
    assert!(!plain.contains("inline"), "{plain}");
    let marked = serde_json::to_string(&file(true)).expect("json");
    assert!(marked.contains("\"inline\":true"), "{marked}");

    let read: FileAttachment = serde_json::from_str(&plain).expect("an older sender's file");
    assert!(!read.inline);
    let read: FileAttachment = serde_json::from_str(&marked).expect("marked file");
    assert!(read.inline);
}

/// Spec 099 contracts/nostr-chat-gate.md: a notice is a receipt with `answer` and no lists; a
/// receipt without `answer` reads as before.
#[test]
fn a_receipt_carries_an_answer_and_one_without_reads_as_before() {
    let notice = Receipt {
        v: VERSION,
        from: "aa".into(),
        card: "haex:card:x".into(),
        thread: To::Direct("bb".into()),
        delivered: vec![],
        read: vec![],
        answer: Some(Answer::Blocked),
        answer_sequence: Some(1),
        answer_decision_hlc: Some("revision".into()),
    };
    let json = serde_json::to_value(&notice).expect("serialize");
    assert_eq!(json["answer"], "blocked");
    assert_eq!(json["answerSequence"], 1);
    assert_eq!(json["answerDecisionHlc"], "revision");
    assert!(json.get("delivered").is_none() && json.get("read").is_none());
    let back: Receipt = serde_json::from_value(json).expect("parse");
    assert_eq!(back, notice);

    let old: Receipt = serde_json::from_str(
        r#"{"v":1,"from":"aa","card":"c","thread":{"direct":"bb"},"delivered":["e1"]}"#,
    )
    .expect("an old receipt");
    assert_eq!(old.answer, None);
    assert_eq!(old.answer_sequence, None);
    assert_eq!(old.delivered, ["e1"]);
    assert_eq!(
        Answer::parse(Answer::Accepted.as_str()),
        Some(Answer::Accepted)
    );
    assert_eq!(Answer::parse("maybe"), None);
}

fn file(name: &str, inline: bool) -> Attachment {
    Attachment::File(FileAttachment {
        name: name.into(),
        mime: "application/pdf".into(),
        size: 5,
        sha256: "aa".into(),
        blossom: BlobRef {
            url: "https://b/aa".into(),
            sha256: "bb".into(),
            key: "cc".into(),
        },
        inline,
    })
}

/// Research R2 as amended 2026-12-23: a message that does not fit one wrap travels whole, its text
/// and its attachments, as a message file; the receiver reads back what was sent.
#[test]
fn a_message_file_carries_the_text_and_the_attachments_whole() {
    let attachments: Vec<_> = (0..MAX_ATTACHMENTS)
        .map(|index| file(&format!("{index}-{}.pdf", "ä".repeat(250)), false))
        .collect();
    let text = "😀".repeat(5_000);

    let bytes = message_file(&text, &attachments).expect("encodes");
    let body = read_message_file(&bytes).expect("reads");

    assert_eq!(body.text, text);
    assert_eq!(body.attachments, attachments);
}

#[test]
fn a_message_file_at_the_bounds_encodes_and_one_over_them_is_damaged() {
    // Every control character escapes to six bytes: the largest file a text at the bound makes.
    let worst = "\u{1}".repeat(MAX_TEXT_CHARS);
    let bytes = message_file(&worst, &[file("a.pdf", false)]).expect("within the bound");
    assert!(bytes.len() as u64 <= MAX_MESSAGE_FILE_BYTES);
    read_message_file(&bytes).expect("reads");

    let damaged = |bytes: &[u8]| {
        read_message_file(bytes)
            .expect_err("damaged")
            .to_string()
            .contains("chat.file.damaged")
    };
    let long = serde_json::to_vec(&MessageBody {
        text: "x".repeat(MAX_TEXT_CHARS + 1),
        attachments: Vec::new(),
        file_shares: Vec::new(),
    })
    .expect("json");
    assert!(damaged(&long), "a text over the bound");
    let many = serde_json::to_vec(&MessageBody {
        text: String::new(),
        attachments: (0..=MAX_ATTACHMENTS)
            .map(|_| file("a.pdf", false))
            .collect(),
        file_shares: Vec::new(),
    })
    .expect("json");
    assert!(damaged(&many), "too many attachments");
    let nested = serde_json::to_vec(&MessageBody {
        text: "hallo".into(),
        attachments: vec![file(MESSAGE_FILE_NAME, true)],
        file_shares: Vec::new(),
    })
    .expect("json");
    assert!(damaged(&nested), "a message file inside a message file");
    assert!(damaged(b"Hallo Welt"), "not JSON");
}

fn share_ref() -> FileShareRef {
    FileShareRef {
        share: "3f0c2f0e-6f0a-5b1c-9d2e-0a1b2c3d4e5f".into(),
        device: "ab".repeat(32),
        name: "Urlaub.mp4".into(),
        mime: "video/mp4".into(),
        size: 8 * 1024 * 1024 * 1024,
    }
}

/// An envelope from "aa" to "bb" with `file_shares`, as JSON.
fn with_shares(file_shares: Vec<FileShareRef>) -> serde_json::Value {
    let mut envelope = message(
        "Dateifreigabe: Urlaub.mp4",
        Vec::new(),
        "aa",
        "haex:card:x",
        To::Direct("bb".into()),
        1,
    )
    .expect("message");
    let Body::Message(body) = &mut envelope.body;
    body.file_shares = file_shares;
    serde_json::to_value(&envelope).expect("json")
}

fn read_body(json: serde_json::Value) -> MessageBody {
    let envelope: Envelope = serde_json::from_value(json).expect("envelope");
    let Body::Message(body) = envelope.body;
    body
}

/// Spec 125 contracts/chat-share-card.md.
#[test]
fn a_share_card_travels_beside_the_text_and_is_left_out_when_there_is_none() {
    let json = with_shares(vec![share_ref()]);
    assert_eq!(json["body"]["fileShares"][0]["name"], "Urlaub.mp4");
    assert_eq!(read_body(json).file_shares, [share_ref()]);

    let without = with_shares(Vec::new());
    assert!(without["body"].get("fileShares").is_none(), "{without}");
    assert!(read_body(without).file_shares.is_empty());
}

#[test]
fn a_build_from_before_share_cards_still_reads_the_text() {
    /// [`MessageBody`] as version 3.2 has it.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OldBody {
        #[serde(default)]
        text: String,
        #[serde(default)]
        attachments: Vec<Attachment>,
    }
    let json = with_shares(vec![share_ref()]);
    let old: OldBody = serde_json::from_value(json["body"].clone()).expect("old build");
    assert_eq!(old.text, "Dateifreigabe: Urlaub.mp4");
    assert!(old.attachments.is_empty());
}

#[test]
fn a_bad_share_card_costs_neither_the_text_nor_the_other_cards() {
    let good = serde_json::to_value(share_ref()).expect("json");
    let mut entries = vec![good.clone(), serde_json::json!("no object")];
    for (field, value) in [
        ("share", serde_json::json!(123)),
        ("share", serde_json::json!("../../etc")),
        ("device", serde_json::json!("abc")),
        ("name", serde_json::json!("")),
        ("name", serde_json::json!("x".repeat(256))),
        ("size", serde_json::json!(-1)),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        entries.push(bad);
    }
    let mut json = with_shares(vec![share_ref()]);
    json["body"]["fileShares"] = serde_json::Value::Array(entries);
    let body = read_body(json.clone());
    assert_eq!(body.text, "Dateifreigabe: Urlaub.mp4");
    assert_eq!(body.file_shares, [share_ref()]);

    json["body"]["fileShares"] = serde_json::json!({ "not": "a list" });
    assert!(read_body(json).file_shares.is_empty());
}
