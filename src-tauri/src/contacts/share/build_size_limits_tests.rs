//! That a share over the limit is too large and when its QR code fits.

use super::*;

#[tokio::test]
async fn a_share_over_the_limit_is_too_large_and_the_qr_code_only_fits_a_short_one() {
    let vault = test_vault();
    let small = anna(&vault).await;
    let options = options_of(&vault, &small).await;
    let output = share(&vault, &small, everything(&options))
        .await
        .expect("share");
    assert!(output.link.len() <= QR_MAX);
    assert!(output
        .qr_svg
        .as_deref()
        .is_some_and(|svg| svg.contains("<svg")));
    assert_eq!(
        usize::try_from(output.size).unwrap(),
        output.link.chars().count()
    );

    let big = vault
        .service
        .create(
            &Caller::User,
            &[],
            person(
                "Bert",
                "Groß",
                (0..4)
                    .map(|n| value("custom", "custom:Notiz", &format!("{n}{}", "x".repeat(900))))
                    .collect(),
            ),
        )
        .await
        .expect("create")
        .id;
    let options = options_of(&vault, &big).await;
    let output = share(&vault, &big, everything(&options))
        .await
        .expect("share");
    assert!(output.link.len() > QR_MAX);
    assert!(output.qr_svg.is_none(), "too large for a QR code");
    assert_eq!(read(&output).envelope.values.len(), 4);

    let huge = vault
        .service
        .create(
            &Caller::User,
            &[],
            person(
                "Hugo",
                "Riese",
                (0..60)
                    .map(|n| {
                        value(
                            "custom",
                            "custom:Notiz",
                            &format!("{n}{}", "y".repeat(4_000)),
                        )
                    })
                    .collect(),
            ),
        )
        .await
        .expect("create")
        .id;
    let options = options_of(&vault, &huge).await;
    assert!(matches!(
        share(&vault, &huge, everything(&options)).await,
        Err(HaexError::ShareTooLarge)
    ));
}
