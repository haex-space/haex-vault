//! `browser.type` and `browser.select` (spec 065 US2), on top of operating a page
//! ([`super::Acting`]).

use serde_json::json;
use tokio::time::Instant;

use super::{keyboard, shown_fields, view_changed, Acting};
use crate::agent_browser::calls::browser_error;
use crate::agent_browser::cdp::input;
use crate::agent_browser::personal::{form_carries_personal, personal_hint};
use crate::agent_browser::prompts::Effect;
use crate::agent_browser::submit::named_submitting;
use crate::agent_browser::tab::Tab;
use crate::chat::tools::native_action::{NativeError, NativeReply};

impl Acting<'_> {
    /// `browser.type`: replaces the field's text; `submit` presses Enter, which submits.
    pub(super) async fn type_text(
        &self,
        tab: &Tab,
        element: u32,
        text: &str,
        submit: bool,
        mode: Option<&str>,
    ) -> Result<NativeReply, NativeError> {
        let presses = match mode {
            None | Some("text") => None,
            Some("keys") => Some(keyboard::key_presses(text)?),
            Some(_) => {
                return Err(NativeError::invalid_input(Some("mode"), "text or keys"));
            }
        };
        // Before the field gets the focus and its text is selected: a website the agent may only
        // read is not touched at all.
        self.operable(&tab.url().await.map_err(browser_error)?)?;
        let target = self.target(tab, json!({ "focus": element })).await?;
        if target.not_field {
            return Err(NativeError::invalid_input(
                Some("element"),
                "not a field to type into",
            ));
        }
        self.operable(&target.url)?;
        let target = if submit {
            target
        } else {
            let asked = Instant::now();
            self.approve("browser.type", Effect::Change, &target, Vec::new())
                .await?;
            self.still(asked, target, self.target(tab, json!({ "focus": element })))
                .await?
        };
        tab.take_refusal();
        let events = tab.events();
        match &presses {
            None => self
                .session
                .own(input::insert_text(self.connection, &tab.session, text))
                .await
                .map_err(browser_error)?,
            Some(presses) => {
                for press in presses {
                    self.still_running()?;
                    self.session
                        .own(input::press(self.connection, &tab.session, press))
                        .await
                        .map_err(browser_error)?;
                }
            }
        }
        if submit {
            // The question shows the form as it would be sent, with what was just typed. It is
            // asked only when the form carries personal data (a search sends none): else Enter
            // is a change like the typing before it.
            // Looked at without moving the focus: it stays on what was typed into.
            let form = self.target(tab, json!({ "target": element })).await?;
            // Typing may have renumbered the page: another element's form would decide.
            if form.kind != target.kind || form.facts != target.facts {
                return Err(view_changed());
            }
            let (effect, fields) = if form_carries_personal(&form.fields)
                || personal_hint(&form.form_autocomplete)
                || named_submitting(&form.default_submit)
            {
                (Effect::Submit, shown_fields(&form.fields))
            } else {
                (Effect::Change, Vec::new())
            };
            let asked = Instant::now();
            let submits = self
                .approve("browser.type", effect, &target, fields)
                .await?;
            self.still(
                asked,
                form,
                self.target(tab, json!({ "focusElement": element })),
            )
            .await?;
            self.arm(tab, submits);
            self.still_running()?;
            let entered = self
                .session
                .own(input::enter(self.connection, &tab.session))
                .await;
            if entered.is_err() {
                self.session.disarm();
            }
            entered.map_err(browser_error)?;
        }
        self.finish(tab, events).await
    }

    /// `browser.select`: chooses the option with that value or text.
    pub(super) async fn select(
        &self,
        tab: &Tab,
        element: u32,
        value: &str,
    ) -> Result<NativeReply, NativeError> {
        let target = self.target(tab, json!({ "target": element })).await?;
        if target.kind != "select" {
            return Err(NativeError::invalid_input(
                Some("element"),
                "not a selection list",
            ));
        }
        self.operable(&target.url)?;
        let asked = Instant::now();
        self.approve("browser.select", Effect::Change, &target, Vec::new())
            .await?;
        self.still(
            asked,
            target,
            self.target(tab, json!({ "target": element })),
        )
        .await?;
        tab.take_refusal();
        let events = tab.events();
        let chosen = self
            .target(tab, json!({ "choose": element, "value": value }))
            .await?;
        if chosen.not_select {
            return Err(NativeError::invalid_input(
                Some("element"),
                "not a selection list",
            ));
        }
        if chosen.no_option {
            return Err(NativeError::invalid_input(Some("value"), "no such option"));
        }
        self.finish(tab, events).await
    }
}
