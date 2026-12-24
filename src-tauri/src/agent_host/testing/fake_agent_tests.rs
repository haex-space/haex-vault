use std::path::PathBuf;
use std::time::Duration;

use tokio::time::timeout;

use super::{big_text, ControlCall, FakeLauncher, Script};
use crate::agent_host::host::agent::{
    parse_line, AgentError, AgentLauncher, AgentSession, Line, LineReader, Next, RequestKind,
    StartError, StartSpec,
};

fn spec() -> StartSpec {
    StartSpec {
        project_dir: PathBuf::from("/work/b"),
        agent: "claude".into(),
        prompt: "go".into(),
        worktree: false,
    }
}

async fn start(script: Script) -> (AgentSession, FakeLauncher) {
    let launcher = FakeLauncher::new([script]);
    let session = launcher.start(spec()).await.expect("start");
    (session, launcher)
}

#[tokio::test]
async fn the_script_comes_out_as_lines_of_the_host_format_in_order() {
    let (session, _) = start(
        Script::new()
            .text("looking at the failing test")
            .tool_call("read_file", "src/lib.rs")
            .tool_result("read_file", "fn main() {}")
            .malformed_line()
            .copy_of("11111111-1111-4111-8111-111111111111")
            .finish(),
    )
    .await;
    let mut reader = LineReader::new(session.driver);
    assert_eq!(
        reader.next().await,
        Next::Line(Line::Text {
            text: "looking at the failing test".into()
        })
    );
    assert_eq!(
        reader.next().await,
        Next::Line(Line::ToolCall {
            name: "read_file".into(),
            input: "src/lib.rs".into()
        })
    );
    assert_eq!(
        reader.next().await,
        Next::Line(Line::ToolResult {
            name: "read_file".into(),
            text: "fn main() {}".into(),
            bytes: 12
        })
    );
    assert!(matches!(reader.next().await, Next::Line(Line::Raw(_))));
    assert_eq!(
        reader.next().await,
        Next::Line(Line::Copy {
            parent_session: "11111111-1111-4111-8111-111111111111".into()
        })
    );
    assert_eq!(reader.next().await, Next::Finished);
}

#[tokio::test]
async fn a_big_result_is_one_line_with_its_full_size() {
    let (mut session, _) = start(
        Script::new()
            .tool_result("read_file", big_text(10 << 20))
            .finish(),
    )
    .await;
    let line = session.driver.next_line().await.expect("a line");
    assert!(line.len() > 10 << 20);
    assert!(matches!(
        parse_line(&line),
        Line::ToolResult { bytes, .. } if bytes == 10 << 20
    ));
}

#[tokio::test(start_paused = true)]
async fn ask_waits_for_the_answer_and_then_goes_on() {
    let (mut session, launcher) = start(
        Script::new()
            .ask("r1", "Which branch?")
            .text("thanks")
            .finish(),
    )
    .await;
    let question = parse_line(&session.driver.next_line().await.expect("question"));
    assert!(matches!(
        question,
        Line::Question { ref request, kind: RequestKind::Question, .. } if request == "r1"
    ));
    assert!(
        timeout(Duration::from_secs(60), session.driver.next_line())
            .await
            .is_err(),
        "nothing happens before the answer"
    );

    session.control.answer("r1", "main").await.expect("answer");
    assert_eq!(
        parse_line(&session.driver.next_line().await.expect("after")),
        Line::Text {
            text: "thanks".into()
        }
    );
    assert_eq!(
        launcher.agent(0).calls(),
        vec![ControlCall::Answer {
            request: "r1".into(),
            text: "main".into()
        }]
    );
}

#[tokio::test]
async fn an_answer_to_a_question_that_was_not_asked_or_was_answered_is_an_error() {
    let (session, _) = start(Script::new().ask("r1", "?").finish()).await;
    assert!(session.control.answer("r9", "x").await.is_err());
    let mut driver = session.driver;
    driver.next_line().await.expect("question");
    session.control.answer("r1", "a").await.expect("first");
    assert!(session.control.answer("r1", "b").await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_pause_holds_until_the_test_releases_it() {
    let (mut session, launcher) = start(
        Script::new()
            .text("before")
            .pause("point-a")
            .text("after")
            .finish(),
    )
    .await;
    assert!(session.driver.next_line().await.is_some());
    assert!(timeout(Duration::from_secs(60), session.driver.next_line())
        .await
        .is_err());
    launcher.agent(0).release("point-a");
    assert_eq!(
        parse_line(&session.driver.next_line().await.expect("after")),
        Line::Text {
            text: "after".into()
        }
    );
}

#[tokio::test]
async fn cancelling_a_read_keeps_the_lines_already_written() {
    let (mut session, launcher) = start(Script::new().pause("p").text("kept").finish()).await;
    for _ in 0..3 {
        assert!(
            timeout(Duration::from_millis(10), session.driver.next_line())
                .await
                .is_err()
        );
    }
    launcher.agent(0).release("p");
    assert!(session.driver.next_line().await.is_some());
}

#[tokio::test]
async fn a_crash_and_a_script_without_a_finish_end_the_output_without_one() {
    for script in [Script::new().text("a").crash(), Script::new().text("a")] {
        let (session, _) = start(script).await;
        let mut reader = LineReader::new(session.driver);
        assert!(matches!(reader.next().await, Next::Line(_)));
        assert_eq!(reader.next().await, Next::Crashed);
    }
}

#[tokio::test]
async fn the_host_instructions_and_interrupts_are_recorded_and_a_stop_ends_the_agent() {
    let (session, launcher) = start(Script::new().text("a").pause("never").text("b")).await;
    session
        .control
        .instruct("be brief")
        .await
        .expect("instruct");
    session.control.interrupt().await.expect("interrupt");
    session.control.stop().await.expect("stop");
    let mut reader = LineReader::new(session.driver);
    let mut ended = reader.next().await;
    while matches!(ended, Next::Line(_)) {
        ended = reader.next().await;
    }
    assert_eq!(ended, Next::Finished, "after a stop the agent says finish");
    assert_eq!(
        launcher.agent(0).calls(),
        vec![
            ControlCall::Instruct("be brief".into()),
            ControlCall::Interrupt,
            ControlCall::Stop
        ]
    );
}

#[tokio::test]
async fn an_answer_at_the_machine_ends_the_question_and_a_later_answer_is_already_answered() {
    let (mut session, launcher) = start(Script::new().ask("r1", "Which branch?").finish()).await;
    assert!(matches!(
        parse_line(&session.driver.next_line().await.expect("the question")),
        Line::Question { .. }
    ));
    let agent = launcher.agent(0);
    agent.typed_at_machine("use main");
    agent.answered_at_machine("r1");
    assert_eq!(
        parse_line(&session.driver.next_line().await.expect("input")),
        Line::Input {
            text: "use main".into()
        }
    );
    assert_eq!(
        parse_line(&session.driver.next_line().await.expect("answered")),
        Line::Answered {
            request: "r1".into()
        }
    );
    assert_eq!(
        parse_line(&session.driver.next_line().await.expect("finish")),
        Line::Finish,
        "the question is over, the script goes on"
    );
    assert_eq!(
        session.control.answer("r1", "main").await,
        Err(AgentError::AlreadyAnswered)
    );
    assert!(
        session.driver.next_line().await.is_none(),
        "the output ends"
    );
}

#[tokio::test]
async fn an_unseen_answer_at_the_machine_only_refuses_the_answer() {
    let (mut session, launcher) = start(Script::new().ask("r1", "?").finish()).await;
    session.driver.next_line().await.expect("the question");
    launcher.agent(0).answered_at_machine_unseen("r1");
    assert_eq!(
        session.control.answer("r1", "main").await,
        Err(AgentError::AlreadyAnswered)
    );
    assert_eq!(
        parse_line(&session.driver.next_line().await.expect("finish")),
        Line::Finish
    );
    assert!(launcher.agent(0).calls().is_empty());
}

#[tokio::test]
async fn the_launcher_starts_one_agent_per_script_and_remembers_what_it_was_started_with() {
    let launcher = FakeLauncher::new([Script::new().finish(), Script::new().finish()]);
    launcher.start(spec()).await.expect("first");
    launcher.start(spec()).await.expect("second");
    assert_eq!(launcher.specs(), vec![spec(), spec()]);
    assert!(matches!(
        launcher.start(spec()).await,
        Err(StartError::Failed(_))
    ));
}

#[test]
fn big_text_has_the_size_asked_for() {
    assert_eq!(big_text(0).len(), 0);
    assert_eq!(big_text(1000).len(), 1000);
}
