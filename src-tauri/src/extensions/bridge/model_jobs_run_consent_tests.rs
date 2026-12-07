//! How a granted model answers a job and how a missing grant, no fitting model or a model outside the device asks the user first.

use super::*;

#[test]
fn a_granted_model_answers_and_the_extension_hears_the_result_with_its_provenance() {
    let s = setup();
    let (_, rows) = models(&s, "http://localhost:11434/v1", &["qwen3"], false);
    let source = scripted(&s, &[(&rows[0].id, Script::Answer(GOOD.into()))]);
    allow(&s, "model", "medium", &rows[0].id, "granted");

    let answer = start(&s, &job(vec![step()])).unwrap();

    assert_eq!(answer["status"], "running");
    let data = completion(&s);
    let result = json!({ "texts": ["Das ist ein Test."] });
    assert_eq!(
        data,
        json!({
            "jobId": job_id(&answer).to_string(),
            "status": "completed",
            "result": { "steps": [{ "id": "fix", "result": result }], "final": result },
            "provenance": [{
                "stepId": "fix", "formatName": "text-fix", "formatVersion": 1,
                "attempts": [{ "model": "qwen3", "place": "this_device", "effort": "none",
                               "outcome": "used" }]
            }]
        })
    );
    assert_eq!(source.asked(), [rows[0].id.clone()]);
    assert!(
        s.ctx.host.model_jobs().get(job_id(&answer)).is_none(),
        "HaexVault forgets the job after its event (FR-028)"
    );
}

#[test]
fn without_a_grant_the_user_is_asked_for_a_fitting_model_and_no_model_is_called() {
    let s = setup();
    let (_, rows) = models(&s, "http://localhost:11434/v1", &["a", "b"], false);
    let source = scripted(&s, &[]);
    let details = prompt_of(start(&s, &job(vec![step()])));

    assert_eq!(
        details,
        json!({
            "resourceType": "model", "action": "none", "target": rows[0].id, "needs": ["text"]
        })
    );
    assert!(source.asked().is_empty());
    let asked = s.recorded.0.lock().unwrap().clone();
    assert!(asked.iter().any(|(name, _)| name == PERMISSION_REQUEST));
}

#[test]
fn no_fitting_model_is_no_capable_model_and_a_refused_one_is_consent_denied() {
    let s = setup();
    let (_, rows) = models(&s, "http://localhost:11434/v1", &["text"], false);
    scripted(&s, &[]);
    // Granted, but it takes no image.
    allow(&s, "model", "high", &rows[0].id, "granted");
    assert_eq!(
        refused(start(&s, &job(vec![image_step()]))),
        (8001, json!("no_capable_model"))
    );

    let (_, vision) = models(&s, "http://localhost:11434/v1", &["vision"], true);
    allow(&s, "model", "high", &vision[0].id, "denied");
    assert_eq!(
        refused(start(&s, &job(vec![image_step()]))),
        (1002, json!("consent_denied"))
    );
}

#[test]
fn a_model_outside_the_device_needs_consent_before_anything_is_sent() {
    let s = setup();
    let (cloud, rows) = models(&s, "https://api.example.com/v1", &["cloud"], true);
    let source = scripted(&s, &[(&rows[0].id, Script::Answer(GOOD.into()))]);
    allow(&s, "model", "low", &rows[0].id, "granted");

    let details = prompt_of(start(&s, &job(vec![image_step()])));

    assert_eq!(
        details,
        json!({
            "resourceType": "modelDestination", "action": "send",
            "target": cloud.id.to_string(),
            "transfer": { "kinds": ["text", "image"], "textBytes": 49, "imageCount": 1,
                          "imageBytes": 8, "earlierResult": false }
        })
    );
    assert!(source.asked().is_empty(), "nothing leaves without consent");

    allow(
        &s,
        "modelDestination",
        "send",
        &cloud.id.to_string(),
        "denied",
    );
    assert_eq!(
        refused(start(&s, &job(vec![image_step()]))),
        (1002, json!("consent_denied"))
    );
    assert!(source.asked().is_empty());

    // The user changes their mind: the same row now grants.
    allow(
        &s,
        "modelDestination",
        "send",
        &cloud.id.to_string(),
        "granted",
    );
    start(&s, &job(vec![image_step()])).unwrap();
    let data = completion(&s);
    assert_eq!(data["status"], "completed");
    assert_eq!(data["provenance"][0]["attempts"][0]["place"], "cloud");
    assert_eq!(source.asked(), [rows[0].id.clone()]);
}
