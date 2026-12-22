//! What the viewer opens and how it takes the file ending from the type.

use super::*;

#[test]
fn the_viewer_opens_documents_and_media_but_no_programs_or_pages() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let open = |name: &str| {
        call(
            &ctx,
            "extension_filesystem_open_file",
            &json!({ "data": [1], "fileName": name }),
        )
    };
    for name in ["report.PDF", "photo.jpeg", "talk.mp4"] {
        assert_eq!(open(name).unwrap()["success"], true, "{name}");
    }
    let validation = ExtensionErrorCode::Validation.as_u16();
    for name in [
        "setup.exe",
        "run.bat",
        "start.desktop",
        "page.html",
        "drawing.svg",
        "macro.docm",
        "no-extension",
        "report.pdf.",
        "report.bat:x.pdf",
    ] {
        assert_eq!(code(open(name)), validation, "{name}");
    }
    assert_eq!(lock_or_recover(&s.dialogs.opened).len(), 3);
}

#[test]
fn the_viewer_takes_its_ending_from_the_type_when_the_name_has_none() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    let open = |name: &str, mime: &str| {
        call(
            &ctx,
            "extension_filesystem_open_file",
            &json!({ "data": [1], "fileName": name, "mimeType": mime }),
        )
    };
    for (name, mime) in [
        ("scan", "application/pdf"),
        ("photo", "image/jpeg"),
        ("notes", "text/plain; charset=utf-8"),
        ("server.log", "application/octet-stream"),
        // A viewable ending of the name stays as it is.
        ("report.pdf", "application/octet-stream"),
        // A name with a foreign ending gets the type's ending after it, so the system never
        // sees `.bin` as the ending.
        ("report.bin", "application/pdf"),
        // The type is matched without regard to case; a trailing dot is dropped.
        ("upper", "Application/PDF"),
        ("report.", "application/pdf"),
    ] {
        assert_eq!(open(name, mime).unwrap()["success"], true, "{name}");
    }
    let opened: Vec<String> = lock_or_recover(&s.dialogs.opened)
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        opened,
        [
            "scan.pdf",
            "photo.jpg",
            "notes.txt",
            "server.log",
            "report.pdf",
            "report.bin.pdf",
            "upper.pdf",
            "report.pdf",
        ]
    );

    let validation = ExtensionErrorCode::Validation.as_u16();
    assert_eq!(code(open("page", "text/html")), validation);
    assert_eq!(code(open("image", "image/svg+xml")), validation);
    assert_eq!(code(open("blob", "application/octet-stream")), validation);
    assert_eq!(code(open("tool", "application/x-msdownload")), validation);
    assert_eq!(code(open("evil:x", "application/pdf")), validation);
}
