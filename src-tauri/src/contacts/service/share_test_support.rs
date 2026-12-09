//! What only the tests need of `share`: helpers that are no part of the app.

use super::*;

impl ContactsService {
    /// Reads a text in with every default choice, as a new contact or into `contact`: what one
    /// click on "Übernehmen" does.
    pub(crate) async fn accept_defaults(
        &self,
        text: String,
        contact: Option<String>,
    ) -> Result<Contact> {
        let target = match contact {
            Some(id) => ContactShareTarget::Contact { id },
            None => ContactShareTarget::New,
        };
        let seen = self
            .share_preview(&Caller::User, text.clone(), Some(target.clone()))
            .await?;
        self.share_accept(
            &Caller::User,
            text,
            target,
            Vec::new(),
            seen.target_revision,
        )
        .await
    }
}
