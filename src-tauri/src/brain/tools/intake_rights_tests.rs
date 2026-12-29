//! What a profile that may only read, or may not read, gets out of the knowledge base.

use super::*;

/// The open vault of [`World`] as the executor sees it.
struct OpenWorld {
    db: VaultDb,
    paths: VaultPaths,
    device: uuid::Uuid,
    settings: Settings,
}

impl BrainEnv for OpenWorld {
    fn database(&self) -> Result<VaultDb, HaexError> {
        Ok(self.db.clone())
    }

    fn open_vault<'a>(&'a self, _db: &'a VaultDb) -> BoxFuture<'a, Result<OpenVault, HaexError>> {
        Box::pin(async {
            Ok(OpenVault {
                key: PortsKey {
                    vault: "v".into(),
                    device: self.device,
                    settings: self.settings.clone(),
                },
                paths: self.paths.clone(),
            })
        })
    }
}

async fn quote_checks(db: &VaultDb) -> i64 {
    db.read(|q| {
        q.query_row("SELECT count(*) FROM quote_check", &[], |row| {
            row.get::<_, i64>(0)
        })
    })
    .await
    .expect("read")
    .expect("a count")
}

async fn set_knowledge_read(db: &VaultDb, level: OperateLevel) {
    db.write(move |tx| {
        let mut rights = profile_rights(tx, STANDARD_PROFILE_ID)?;
        rights
            .operate
            .insert(KNOWLEDGE_READ_SCOPE.to_owned(), level);
        store::set_rights(tx, STANDARD_PROFILE_ID, &rights)
    })
    .await
    .expect("rights");
}

#[tokio::test]
async fn a_profile_that_only_reads_records_nothing_for_an_expired_claim() {
    let mut world = World::new();
    // Old enough that the claim has expired by the system clock the executor uses.
    world.clock = FixedClock::new(Timestamp::from_unix_seconds(1_500_000_000));
    let text = "Das Pendel hat die Masse m = 0,50 kg.";
    let file = world._dir.path().join("a.txt");
    std::fs::write(&file, text).expect("a source file");
    let source = file.to_str().expect("a utf-8 path").to_owned();
    let proposed = world.quoted(
        &source,
        text,
        json!({ "structured": serde_json::from_str::<Value>(MASS).expect("json") }),
    );
    let stored = world.run(&assistant(), PROPOSE, proposed).expect("a claim");
    assert_eq!(stored["stage"], "integrated", "{stored}");
    let actions = BrainActions::new(OpenWorld {
        db: world.db.clone(),
        paths: VaultPaths::new(world._dir.path()),
        device: world.device.parse().expect("a uuid"),
        settings: Settings {
            permitted_sources: vec![source],
            ..Settings::default()
        },
    });
    let before = quote_checks(&world.db).await;
    let ask = || async {
        let session = ActiveSession {
            model_id: "qwen".into(),
            provider_id: None,
            provider_kind: ProviderKind::ApiKey,
            adapter: Arc::new(Silent),
            tokenizer_repo: String::new(),
            context_window: None,
            engine: None,
        };
        let call = NativeCall::builtin(PermissionMode::Plan);
        let input = json!({ "question": "Pendel" });
        agent_task::within(
            AgentTask::of_turn("turn", &session),
            actions.run(ASK, input, &call, &CancellationToken::new()),
        )
        .await
        .expect("an answer");
    };

    set_knowledge_read(&world.db, OperateLevel::Read).await;
    ask().await;
    assert_eq!(quote_checks(&world.db).await, before);

    // With write access the same question checks the claim again, so it was due.
    set_knowledge_read(&world.db, OperateLevel::Write).await;
    ask().await;
    assert!(quote_checks(&world.db).await > before);

    // The fetch port is a blocking client, which may not be dropped on the runtime.
    tauri::async_runtime::spawn_blocking(move || drop(actions))
        .await
        .expect("dropped");
}

struct Silent;

#[async_trait]
impl ProviderAdapter for Silent {
    async fn list_models(&self) -> Result<Vec<ProviderModel>, AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(&self, _: ChatRequest) -> Result<AdapterStream, AdapterError> {
        unreachable!("no test here asks it")
    }
}

#[test]
fn a_caller_that_may_not_read_is_not_shown_the_claim_it_supports() {
    let world = World::new();
    let value: Value = serde_json::from_str(MASS).expect("json");
    let text = "Das Pendel hat die Masse m = 0,50 kg.";
    let first = world.quoted("a.txt", text, json!({ "structured": value.clone() }));
    let shown = world.run(&assistant(), PROPOSE, first).expect("a proposal");
    assert!(shown["claim"].is_object(), "{shown}");

    let second = world.quoted("b.txt", text, json!({ "structured": value }));
    let withheld = world
        .call_as(&assistant(), None, false, PROPOSE, second)
        .expect("a proposal");
    assert_eq!(
        withheld["recorded"]["kind"], "attached_support",
        "{withheld}"
    );
    assert_eq!(withheld["claim"], Value::Null);

    let third = world.quoted("c.txt", "Das Pendel hat die Masse m = 0,70 kg.", {
        let mut other: Value = serde_json::from_str(MASS).expect("json");
        other["value"]["value"]["value"] = json!(0.7);
        json!({ "structured": other })
    });
    let contradicting = world
        .call_as(&assistant(), None, false, PROPOSE, third)
        .expect("a proposal");
    assert_eq!(contradicting["stage"], "integrated", "{contradicting}");
    assert_eq!(contradicting["findings"], json!([]));
    assert_eq!(
        world.open().len(),
        1,
        "the disagreement is recorded all the same"
    );
}
