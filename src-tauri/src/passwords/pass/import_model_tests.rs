use super::*;

#[test]
fn what_is_absent_is_left_out_of_the_json_the_window_reads() {
    let preview = PassImportSaved {
        id: None,
        report: PassImportReport {
            title: "T".to_owned(),
            folder_path: Vec::new(),
            tag_name: None,
            not_kept: Vec::new(),
            flagged_codes: 0,
        },
    };
    let json = serde_json::to_value(&preview).expect("json");
    assert!(json.get("id").is_none());
    assert!(json["report"].get("tagName").is_none());
    let code = serde_json::to_value(CodePreview {
        format: "qr".to_owned(),
        label: None,
        flag: None,
    })
    .expect("json");
    assert!(code.get("label").is_none() && code.get("flag").is_none());
}
