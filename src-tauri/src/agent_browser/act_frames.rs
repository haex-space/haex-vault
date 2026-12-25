//! Elements of frames (spec 065 FR-053): a call that names a number of a frame runs the page
//! script in that frame, and the point it reports, which lies in the frame's own view, is moved to
//! where the frame is on the page, so a real click or hover lands on it. The website of the frame
//! is the one the rights are checked against (`Target::url`).

use serde_json::{json, Value};

use super::{element_gone, Acting, Target};
use crate::agent_browser::calls::browser_error;
use crate::agent_browser::cdp::{input, Connection};
use crate::agent_browser::error::BrowserError;
use crate::agent_browser::frames::{self, Attached, FrameSlice};
use crate::agent_browser::read;
use crate::agent_browser::tab::Tab;
use crate::chat::tools::native_action::NativeError;

/// Runs the page script with `args` in the document their element number belongs to.
pub(in crate::agent_browser) async fn script_routed(
    connection: &Connection,
    tab: &Tab,
    mut args: Value,
) -> Result<Value, BrowserError> {
    let Some(slice) = frames::route(&tab.frames(), &mut args) else {
        return read::script(connection, &tab.session, &args).await;
    };
    let mut attached = Attached::new(connection);
    let reply = frames::script(&mut attached, tab, &slice, &args).await;
    attached.release().await;
    reply
}

impl Acting<'_> {
    /// Puts the files at `paths` into the file field of element `element`, in its frame when it
    /// belongs to one.
    pub(super) async fn choose_files(
        &self,
        tab: &Tab,
        element: u32,
        paths: &[String],
    ) -> Result<(), NativeError> {
        let mut args = json!({ "fileElement": element });
        let slice = frames::route(&tab.frames(), &mut args);
        let mut attached = Attached::new(self.connection);
        let chosen = async {
            // The object id holds only for the session it was read through.
            let (session, object) = match &slice {
                None => (
                    tab.session.clone(),
                    read::element(self.connection, &tab.session, &args)
                        .await
                        .map_err(browser_error)?,
                ),
                Some(slice) => {
                    let session = attached
                        .session(tab, slice.host.as_deref())
                        .await
                        .map_err(browser_error)?;
                    let object = read::element_in(self.connection, &session, &slice.frame, &args)
                        .await
                        .map_err(browser_error)?;
                    (session, object)
                }
            };
            let object = object.ok_or_else(element_gone)?;
            self.session
                .own(input::set_files(self.connection, &session, &object, paths))
                .await
                .map_err(browser_error)?;
            Ok::<(), NativeError>(())
        }
        .await;
        attached.release().await;
        chosen
    }

    /// What the script says about the element of `args` in the frame of `slice`, its point moved by
    /// the place of the frame once the script has brought the element into view.
    pub(super) async fn target_in_frame(
        &self,
        tab: &Tab,
        slice: &FrameSlice,
        args: &Value,
    ) -> Result<Target, NativeError> {
        let mut attached = Attached::new(self.connection);
        let reply = frames::script(&mut attached, tab, slice, args).await;
        let place = match &reply {
            Ok(reply) if reply.get("x").is_some() => {
                Some(frames::settled_origin(&mut attached, tab, &slice.chain).await)
            }
            _ => None,
        };
        attached.release().await;
        let mut target: Target = serde_json::from_value(reply.map_err(browser_error)?)
            .map_err(|error| browser_error(BrowserError::Protocol(error.to_string())))?;
        if target.gone {
            return Err(element_gone());
        }
        if let Some(place) = place {
            let place = place.map_err(browser_error)?;
            (target.x, target.y) = place.apply(target.x, target.y);
        }
        Ok(target)
    }

    /// Brings element `element` into view, in its frame when it belongs to one.
    pub(super) async fn bring_into_view(&self, tab: &Tab, element: u32) -> Result<(), NativeError> {
        let mut args = json!({ "scrollTo": element });
        let Some(slice) = frames::route(&tab.frames(), &mut args) else {
            return tab
                .scroll(true, Some(element))
                .await
                .map(drop)
                .map_err(browser_error);
        };
        let mut attached = Attached::new(self.connection);
        let reply = frames::script(&mut attached, tab, &slice, &args).await;
        attached.release().await;
        if reply.map_err(browser_error)?["gone"] == true {
            return Err(element_gone());
        }
        Ok(())
    }
}
