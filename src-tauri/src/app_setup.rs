//! What the app sets up once Tauri has built it and before the first command runs: the
//! environments, bridges and listeners of the features, in the order they depend on each other.

use std::sync::Arc;

#[cfg(target_os = "linux")]
use crate::camera_gate;
use crate::chat::session::ChatState;
#[cfg(feature = "llm-llamacpp")]
use crate::model_jobs;
use crate::navigation_guard;
#[cfg(feature = "platform-probe")]
use crate::platform_probe;
use crate::AppState;
use crate::{
    agent_browser, agent_memory, brain, browser_bridge, chat, cli_tools, consent, contacts,
    deep_link, desktop, diagnostic_log, extensions, file_sync, files, hardware, instances,
    marketplace, mcp_server, message_history, notifications, panic_report, passwords, platform,
    remote_storage, shared_files, sync, system_permissions, tls,
};
use tauri::{Emitter, Manager};

/// Runs as the `setup` hook of the Tauri builder (`crate::run`).
pub(crate) fn setup(app: &mut tauri::App) -> std::result::Result<(), Box<dyn std::error::Error>> {
    // Issue #1336 (RULE-8): a backend panic may reach the attached vault's log and the window; a
    // panic before unlock is not persisted, and the toast says whether the log writer recorded it.
    panic_report::install(app.handle());
    // Spec 085 (research R4): WebKitGTK needs its media stream setting for the scanner.
    #[cfg(target_os = "linux")]
    camera_gate::enable_media_stream(app.handle());
    // Spec 043 (research R2): certificate checks need this on Android before any
    // network service starts.
    tls::init_platform_verifier()?;
    // Spec 043 (FR-011, FR-012): the space the system bars and the keyboard take.
    platform::insets::watch(app.handle());
    // Spec 092 (FR-037): files other apps share to haex-vault wait here until a vault is open.
    shared_files::watch(app.handle());
    // Spec 043 (research R5, R10): the sync's network changes and the phone's name come
    // from the platform on Android; elsewhere both calls do nothing.
    sync::resume::watch_network(app.handle());
    {
        use tauri_plugin_haex_android::HaexAndroidExt;
        hardware::hostname::use_platform_name(app.haex_android().device_name());
    }
    // Spec 106 (FR-023): the log names the state of the local network permission.
    system_permissions::install(app.handle());
    // Spec 098: the log runs in every build; its sink writes into the open vault's folder.
    app.handle().plugin(diagnostic_log::plugin())?;
    diagnostic_log::level::LogLevel::Standard.apply();
    // Spec 117 (research R7): the one throttled event of new history entries reaches the window.
    message_history::notify::install(app.handle());
    // ADR 0033: a poisoned lock of vault state ends its call; the window asks for a restart.
    let app_for_locks = app.handle().clone();
    crate::locks::on_failure(move || {
        let _ = app_for_locks.emit(crate::locks::EVENT_FAILED, ());
    });
    let app_local_data = instances::paths::get_app_local_data(app.handle())?;
    // Spec 084: vaults of the old layout move into their folders first, so the clean-up
    // below and every command see the new one only.
    instances::layout_move::run_at_start(&instances::vault_paths::VaultPaths::new(&app_local_data));
    // Orphan cleanup before any command handler can run, gated by presence (spec 013
    // US4, FR-026, SC-010): only the process alone on this app-local-data directory runs
    // it. A relaunch that starts while the old process is still draining is not alone,
    // so it correctly skips the cleanup here — the old process's own close is what is
    // still tidying up, not a crash to clean up after. A failure inside the cleanup
    // itself is logged but does not abort startup — an orphan just stays around, and
    // `list_instances` filters it out because of its `.pending` marker.
    let app_for_cleanup = app.handle().clone();
    let presence = instances::ProcessPresence::announce(&app_local_data, move || {
        if let Err(e) = instances::cleanup_orphans_on_startup(&app_for_cleanup) {
            log::warn!("startup orphan cleanup failed: {e}");
        }
    })?;
    // Spec 060 research R9: a process the system started for a link, while others run, hands
    // it to them and ends; the window of the one that takes it shows the preview.
    #[cfg(desktop)]
    if deep_link::handed_over_at_start(app.handle(), presence.was_alone()) {
        std::process::exit(0);
    }
    #[cfg(any(target_os = "linux", windows))]
    deep_link::register_for_development(app.handle());
    deep_link::watch_opened_links(app.handle());
    app.manage(presence);
    // Spec 038: deleting the credentials of a storage connection in the password manager
    // warns first (spec 034 FR-034); the provider reads the vault open when it is asked.
    let app_for_usage = app.handle().clone();
    app.state::<AppState>()
        .usage()
        .register(std::sync::Arc::new(
            remote_storage::credentials::StorageUsage::new(move || {
                app_for_usage.try_state::<AppState>()?.database().ok()
            }),
        ));
    // Spec 069 US5: deleting the login entry of a marketplace in the password manager
    // warns first as well.
    let app_for_marketplaces = app.handle().clone();
    app.state::<AppState>()
        .usage()
        .register(std::sync::Arc::new(
            marketplace::credentials::MarketplaceUsage::new(move || {
                app_for_marketplaces
                    .try_state::<AppState>()?
                    .database()
                    .ok()
            }),
        ));
    // Spec 072 FR-081: deleting the entry of the chat's Blossom upload key warns first too.
    let app_for_chat = app.handle().clone();
    app.state::<AppState>()
        .usage()
        .register(std::sync::Arc::new(
            chat::peer::files::upload_key::ChatUsage::new(move || {
                app_for_chat.try_state::<AppState>()?.database().ok()
            }),
        ));
    // Spec 017 US8: what haex-vault does outside its window for extensions (browser, notifications).
    // Spec 072 FR-023: one notifier routes every notification's click, the chat's too.
    let notifier = std::sync::Arc::new(notifications::system::SystemNotifier::new(
        app.handle().clone(),
    ));
    app.manage(std::sync::Arc::clone(&notifier));
    app.state::<AppState>()
        .extensions()
        .set_desktop(std::sync::Arc::new(extensions::desktop::AppDesktop::new(
            app.handle().clone(),
            notifier,
        )));
    // Spec 094: the agent of a subscription that runs a model job starts the tools of the
    // vault that is open when the job asks.
    {
        let handle = app.handle().clone();
        app.state::<AppState>()
            .extensions()
            .set_model_tools(std::sync::Arc::new(move || {
                let state = handle.state::<AppState>();
                cli_tools::tools_of_open_vault(&handle, &state).ok()
            }));
        let handle = app.handle().clone();
        app.state::<AppState>()
            .extensions()
            .set_model_database(std::sync::Arc::new(move || {
                crate::state_utils::active_database(&handle.state::<AppState>()).ok()
            }));
    }
    // Spec 055 FR-033: a job on a locally installed model borrows the chat's model place.
    #[cfg(feature = "llm-llamacpp")]
    app.state::<AppState>()
        .extensions()
        .set_model_local(std::sync::Arc::new(model_jobs::chat_slot::ChatSlot::new(
            app.handle().clone(),
        )));
    // Spec 017, US12: haex-vault's window is built here, not from `tauri.conf.json`, so its
    // document can frame development servers while developer mode is on (`dev_csp`).
    let window = app
        .config()
        .app
        .windows
        .first()
        .cloned()
        .ok_or("tauri.conf.json defines no window")?;
    let host = app.state::<AppState>().extensions();
    // Spec 110 R15: what an extension keeps running reaches the window, which asks at a frame's
    // close and lists it in the settings.
    host.wire_background_events(Arc::new(extensions::commands::frames::WindowEmitter(
        app.handle().clone(),
    )));
    // Spec 044 (research R4): the media server lives as long as the vault session.
    let media = tauri::async_runtime::block_on(files::media::MediaServer::start(
        app.state::<AppState>().gate().token(),
    ))?;
    // Spec 044 (T007, T041): the CI's platform probe, only in builds with the feature.
    #[cfg(feature = "platform-probe")]
    let probe = if platform_probe::requested() {
        Some((
            platform_probe::start(app.handle())?,
            platform_probe::serve_fixtures(&media),
        ))
    } else {
        None
    };
    // Spec 109: frames read their big files from this server, so their policy names its
    // origin and the file calls reach it; both before any frame starts.
    // Spec 110 (FR-027): the end of the vault session cancels every backend call.
    tauri::async_runtime::spawn(extensions::backend::cancel_on_close(
        app.state::<AppState>().gate().token(),
        Arc::clone(&host),
    ));
    host.set_stream_origin(media.origin());
    host.fs.set_media(media.clone());
    app.manage(media);
    #[cfg(feature = "platform-probe")]
    let probing = probe.is_some();
    #[cfg(not(feature = "platform-probe"))]
    let probing = false;
    let navigation_host = Arc::clone(&host);
    let builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &window)?
        // The frame shim for development pages, which haex-vault does not serve (R16).
        .initialization_script_for_all_frames(extensions::protocol::shim::dev_init_script())
        // Spec 044: a reloaded page cannot end the folder watches of the page before it.
        .on_page_load(|window, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Started {
                if let Some(files) = window.try_state::<files::state::FilesState>() {
                    files.unwatch_all();
                }
                // Spec 064: nor its subscriptions to the drive list.
                if let Some(monitor) =
                    window.try_state::<files::local::drives::monitor::DriveMonitor>()
                {
                    monitor.unsubscribe_all();
                }
                if let Some(registry) = window.try_state::<Arc<chat::peer::session::PeerRegistry>>()
                {
                    registry.clear_viewing();
                }
            }
        })
        // #1336 SEC-2: a link or form in text of a model must not take the window to a remote
        // page; links open in the system.
        .on_navigation(move |target| {
            navigation_guard::allowed(target, probing)
                || (navigation_host.dev_frames()
                    && navigation_host.frames.allows_dev_navigation(target))
        })
        .on_web_resource_request(move |request, response| {
            extensions::dev_csp::adjust(&host, request, response);
            #[cfg(feature = "platform-probe")]
            if probing {
                platform_probe::allow_loopback(response);
            }
        });
    #[cfg(feature = "platform-probe")]
    let builder = match &probe {
        Some((port, media)) => {
            builder.initialization_script(platform_probe::init_script(*port, media))
        }
        None => builder,
    };
    builder.build()?;
    // Spec 032: actions of a model's tool call go out as events; `ChatState` is managed
    // without an `AppHandle`, so the emitter is set here.
    // Spec 044: the file browser's places, thumbnail cache and folder watches.
    let files_state = files::state::FilesState::from_app(app.handle());
    // Spec 048 US6: extensions share the encrypted folders the window opened; a vault's
    // close ends the process and them with it (ADR-0003).
    app.state::<AppState>()
        .extensions()
        .encrypted
        .set_folders(std::sync::Arc::clone(&files_state.encrypted));
    app.manage(files_state);
    app.manage(files::transfer::TransferManager::default());
    app.manage(files::search::SearchManager::default());
    // Spec 064 (research R4, R8): the live drive list while a file browser listens.
    app.manage(files::local::drives::monitor::DriveMonitor::new(
        files::local::drives::backend::backend(),
        std::time::Duration::from_secs(2),
    ));
    app.manage(file_sync::service::FileSyncState::default());
    // Spec 044 US6 (ADR 0011): the file actions of the built-in agent run here, without a
    // window; a storage without a grant is asked for through the window.
    // Spec 049: the External Bridge asks the window; it starts when a vault opens.
    let browser_bridge = browser_bridge::BrowserBridge::default();
    browser_bridge.attach(app.handle());
    app.manage(browser_bridge);
    // Spec 021: the MCP access asks the window to register agents.
    let mcp = mcp_server::McpServer::default();
    mcp.attach(app.handle());
    app.manage(mcp);
    // Spec 126: a question can end without the window's own answer; its dialog then goes.
    let handle = app.handle().clone();
    chat::approvals::on_register_decision(app.handle().clone());
    consent::register().on_closed(std::sync::Arc::new(move |id| {
        let _ = handle.emit(consent::EVENT_QUESTION_CLOSED, id);
    }));
    // Spec 065: the agent browser starts on the first browser tool and ends with the vault;
    // its questions go to the window. Only where a device has one (research R13), so the
    // catalog of Android and iOS has no browser tools and no executor for them.
    let agent_browser = agent_browser::AgentBrowser::default();
    app.manage(agent_browser.clone());
    // The filter lists of the tracker blocking are one per device; the settings and the
    // browser share them.
    let tracker_lists = agent_browser::env::device_filter_lists(app.handle());
    app.manage(agent_browser::filter_lists::TrackerLists(
        tracker_lists.clone(),
    ));
    let browser_prompts = agent_browser::prompts::new_browser_prompts();
    app.manage(browser_prompts.clone());
    let browser_sessions = agent_browser::sessions::BrowserSessions::default();
    app.manage(browser_sessions.clone());
    if platform::capabilities().agent_browser {
        let handle = app.handle().clone();
        browser_sessions.set_changed(std::sync::Arc::new(move || {
            let _ = handle.emit(agent_browser::sessions::EVENT_SESSIONS_CHANGED, ());
        }));
        let handle = app.handle().clone();
        browser_prompts.set_emitter(std::sync::Arc::new(move |id, question| {
            let event = agent_browser::prompts::BrowserPromptEvent {
                request_id: id.to_owned(),
                question: question.clone(),
            };
            handle
                .emit(agent_browser::prompts::EVENT_PROMPT, event)
                .is_ok()
        }));
        let handle = app.handle().clone();
        let closed: agent_browser::prompts::ClosedNotice = std::sync::Arc::new(move |closed| {
            let _ = handle.emit(agent_browser::prompts::EVENT_PROMPT_CLOSED, closed);
        });
        app.state::<ChatState>()
            .native_actions
            .add(std::sync::Arc::new(
                agent_browser::executor::BrowserTools::new(
                    std::sync::Arc::new(agent_browser::env::TauriBrowserEnv::new(
                        app.handle().clone(),
                        tracker_lists,
                    )),
                    agent_browser,
                    browser_prompts,
                    closed,
                    browser_sessions,
                ),
            ));
    }
    // Spec 126: an agent sees the screen, where this build and device can show it.
    app.manage(desktop::control::DesktopControls::default());
    #[cfg(all(
        feature = "desktop-control",
        not(any(target_os = "android", target_os = "ios"))
    ))]
    desktop::look::tauri::register(
        app.handle(),
        &app.state::<desktop::control::DesktopControls>(),
        &app.state::<ChatState>().native_actions,
    );
    // Spec 065 research R8: native actions of the built-in agent run in the chat's mode.
    let mode_handle = app.handle().clone();
    app.state::<ChatState>()
        .native_actions
        .set_mode_source(std::sync::Arc::new(move || {
            let handle = mode_handle.clone();
            Box::pin(async move {
                match handle.state::<AppState>().database() {
                    Ok(db) => chat::tools::permission::read_from_vault(&db).await,
                    Err(_) => chat::tools::permission::PermissionMode::Manual,
                }
            })
        }));
    let prompt = files::agent::prompt::PermissionPrompt::default();
    app.manage(prompt.clone());
    let files_env = files::agent::env::TauriEnv::new(app.handle().clone(), prompt);
    let files_agent: files::agent::commands::BuiltinFilesAgent =
        std::sync::Arc::new(files::agent::exec::FilesAgent::builtin(files_env.clone()));
    // Spec 021 US5: external agents get their own file executors next to it.
    app.state::<ChatState>()
        .native_actions
        .add(std::sync::Arc::new(files::agent::agents::FilesAgents::new(
            files_agent.clone(),
            move |id| files::agent::exec::FilesAgent::external(files_env.clone(), id),
        )));
    app.manage(files_agent);
    // Spec 056 US6: the share actions of the built-in agent, confirmed in the window.
    let share_confirm = files::agent::share_confirm::ShareConfirm::default();
    app.manage(share_confirm.clone());
    app.state::<ChatState>()
        .native_actions
        .add(std::sync::Arc::new(
            files::agent::shares::SharesAgent::builtin(files::agent::env::TauriSharesEnv::new(
                app.handle().clone(),
                share_confirm,
            )),
        ));
    // Spec 061 US5: the sync rule actions of the built-in agent, confirmed in the window.
    let sync_rule_confirm = file_sync::agent_confirm::SyncRuleConfirm::default();
    app.manage(sync_rule_confirm.clone());
    app.state::<ChatState>()
        .native_actions
        .add(std::sync::Arc::new(
            file_sync::agent::SyncRulesAgent::builtin(file_sync::agent::TauriSyncRulesEnv::new(
                app.handle().clone(),
                sync_rule_confirm,
            )),
        ));
    // Spec 034 FR-027, spec 021 US5: the password search and the single secret of agents.
    app.state::<ChatState>()
        .native_actions
        .add(std::sync::Arc::new(
            passwords::agent_actions::PasswordsActions::new(
                mcp_server::password_env::TauriPasswordsAgentEnv::new(app.handle().clone()),
            ),
        ));
    // Spec 051 US6, spec 021 US5: the contact actions of the built-in and external agents.
    app.state::<ChatState>()
        .native_actions
        .add(std::sync::Arc::new(
            contacts::agent_actions::ContactsActions::new(
                contacts::agent_actions::TauriContactsAgentEnv::new(app.handle().clone()),
            ),
        ));
    // Spec 097: the shared memory of the agents, for the built-in agent (Abo-Agents in PR C).
    app.state::<ChatState>()
        .native_actions
        .add(std::sync::Arc::new(
            agent_memory::executor::MemoryActions::new(
                agent_memory::executor::TauriMemoryEnv::new(app.handle().clone()),
            ),
        ));
    // haex-brain T068: the knowledge base for the built-in agent; its user actions ask every call.
    app.state::<ChatState>()
        .native_actions
        .add(std::sync::Arc::new(brain::tools::BrainActions::new(
            brain::tools::TauriBrainEnv::new(app.handle().clone()),
        )));
    // Spec 060 US5: the share action for contacts, confirmed in the window every time.
    let contact_share_confirm = contacts::agent_share_confirm::ContactShareConfirm::default();
    app.manage(contact_share_confirm.clone());
    app.state::<ChatState>()
        .native_actions
        .add(std::sync::Arc::new(
            contacts::agent_share::ContactsShareAgent::builtin(
                contacts::agent_share::TauriContactsShareEnv::new(
                    app.handle().clone(),
                    contact_share_confirm,
                ),
            ),
        ));
    // Spec 017, US9: haex-vault's protected places, known places and dialogs for extensions.
    app.state::<AppState>()
        .extensions()
        .fs
        .set_environment(extensions::fs::environment_for(app.handle()));
    let handle = app.handle().clone();
    app.state::<ChatState>()
        .action_bridge
        .set_emitter(std::sync::Arc::new(move |event, payload| {
            let _ = handle.emit(event, payload);
        }));
    Ok(())
}
