//! The desktop tools of the running app, registered once from `setup()` where the device can show
//! its screen.

use std::sync::Arc;

use async_trait::async_trait;
use haex_desktop_control::SessionOptions;
use tauri::{AppHandle, Emitter, Manager};

use super::executor::{LookEnv, LookTools, Reader};
use super::session::Sessions;
use crate::chat::tools::agent_task;
use crate::chat::tools::native_action::NativeExecutors;
use crate::desktop::control::{
    DesktopControls, DesktopQuestion, EVENT_DESKTOP_QUESTION, EVENT_DESKTOP_SESSION,
};
use crate::files::access::Locality;
use crate::mcp_server::grants::Rights;
use crate::AppState;

struct AppEnv(AppHandle);

#[async_trait]
impl LookEnv for AppEnv {
    async fn rights(&self) -> Rights {
        let Ok(db) = self.0.state::<AppState>().database() else {
            return Rights::default();
        };
        let subject = crate::agent_profiles::local::builtin_subject();
        db.read(move |q| crate::agent_profiles::local::rights_for(q, subject.as_ref()))
            .await
            .unwrap_or_default()
    }

    fn reader(&self) -> Reader {
        // Outside a turn the model is unknown and counts as elsewhere.
        match agent_task::current() {
            Some(task) => Reader {
                cloud: task.locality == Locality::Cloud,
                model: task.model,
                provider: task.provider,
                subject: task.subject,
            },
            None => Reader {
                model: String::new(),
                cloud: true,
                provider: None,
                subject: None,
            },
        }
    }

    fn turn(&self) -> String {
        agent_task::current()
            .map(|task| task.id)
            .unwrap_or_default()
    }

    async fn provider_name(&self, reader: &Reader) -> String {
        let (Some(id), Ok(db)) = (reader.provider, self.0.state::<AppState>().database()) else {
            return String::new();
        };
        db.read(|q| crate::storage::providers::list_providers(q))
            .await
            .ok()
            .and_then(|all| all.into_iter().find(|p| p.id == id))
            .map(|p| p.name)
            .unwrap_or_default()
    }
}

pub fn register(app: &AppHandle, controls: &DesktopControls, executors: &NativeExecutors) {
    let Ok(backend) = haex_desktop_control::system() else {
        return;
    };
    let handle = app.clone();
    let sessions = Sessions::new(
        backend,
        Box::new(SessionOptions::default),
        Arc::new(move |view| {
            let _ = handle.emit(EVENT_DESKTOP_SESSION, view);
        }),
    );
    let handle = app.clone();
    controls.prompts.set_emitter(Arc::new(move |id, question| {
        let question = DesktopQuestion {
            request_id: id.to_owned(),
            ..question.clone()
        };
        handle.emit(EVENT_DESKTOP_QUESTION, question).is_ok()
    }));
    let _ = controls.running.set(Arc::new(sessions.clone()));
    executors.add(Arc::new(LookTools {
        env: AppEnv(app.clone()),
        sessions,
        prompts: controls.prompts.clone(),
        register: crate::consent::register().clone(),
        agreed: Default::default(),
        shown_in: Default::default(),
    }));
}
