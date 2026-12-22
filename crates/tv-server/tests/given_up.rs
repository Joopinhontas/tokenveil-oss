//! Requests that nobody waits for any more must not keep the engine busy.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use common::App;
use serde_json::json;
use tv_core::{DetectOptions, Engine, EngineError, Span};

/// Waits on each text with "SLOW" until the test lets it go, and counts them.
#[derive(Default)]
struct SlowEngine {
    state: Mutex<(usize, bool)>,
    released: Condvar,
}

impl SlowEngine {
    fn started(&self) -> usize {
        self.state.lock().unwrap().0
    }

    fn release(&self) {
        self.state.lock().unwrap().1 = true;
        self.released.notify_all();
    }
}

impl Engine for SlowEngine {
    fn version(&self) -> &str {
        "slow"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        if text.contains("SLOW") {
            let mut state = self.state.lock().unwrap();
            state.0 += 1;
            let (_state, waited) = self
                .released
                .wait_timeout_while(state, Duration::from_secs(20), |state| !state.1)
                .unwrap();
            assert!(!waited.timed_out(), "the test never let the engine go");
        }
        Ok(Vec::new())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_given_up_do_not_pile_up_nor_block_the_others() {
    let engine = Arc::new(SlowEngine::default());
    let shared = Arc::clone(&engine);
    let app = App::adjusted(|options| options.engine = shared);
    let mut admin = app.admin().await;
    let alice = app.user(&mut admin, "alice").await;
    let mut bob = app.user(&mut admin, "bob").await;
    let path = "/api/conversations/0/anonymize-preview";

    // Alice asks and hangs up, again and again.
    for number in 0..8 {
        let mut alice = alice.clone();
        let body = json!({ "content": format!("SLOW {number}") });
        let asked = alice.post(path, body);
        let gave_up = tokio::time::timeout(Duration::from_millis(150), asked).await;
        assert!(gave_up.is_err());
    }
    assert_eq!(engine.started(), 2, "one user takes two threads at most");

    let body = json!({ "content": "hello" });
    let answer = tokio::time::timeout(Duration::from_secs(5), bob.post(path, body));
    answer.await.expect("bob waits behind alice").ok();

    engine.release();
    let mut alice = alice.clone();
    alice.post(path, json!({ "content": "done" })).await.ok();
    assert_eq!(engine.started(), 2, "what was given up never starts");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_analysis_given_up_stops_before_its_next_text() {
    let engine = Arc::new(SlowEngine::default());
    let shared = Arc::clone(&engine);
    let app = App::adjusted(|options| options.engine = shared);
    let mut admin = app.admin().await;
    let mut editor = admin.program().await;
    let form = json!({
        "provider": "anthropic", "name": "Contract", "credentials": { "api_key": "good" },
    });
    admin.post("/api/admin/connections", form).await.ok();
    let turn =
        |role: &str, number: usize| json!({ "role": role, "content": format!("SLOW {number}") });
    let body = json!({ "messages": [turn("user", 1), turn("assistant", 2), turn("user", 3)] });
    let asked = editor.post("/api/extension/chat", body);
    // Given up once the first text is being read, however long that takes.
    let reading = async {
        while engine.started() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        _ = asked => panic!("nothing let the engine go"),
        started = tokio::time::timeout(Duration::from_secs(20), reading) => started.unwrap(),
    }
    engine.release();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(engine.started(), 1);
    assert!(app.ai.seen().is_empty());
}
