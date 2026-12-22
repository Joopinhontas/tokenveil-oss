//! A conversation that the members of a project read and write together.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::future::poll_fn;
use std::time::Duration;

use axum::body::Body;
use axum::http::Method;
use common::{App, Client};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tokio::time::timeout;

const CONVERSATIONS: &str = "/api/conversations";

/// Alice owns a project that Bob and Carol may use. Dave is nobody to them.
struct Team {
    app: App,
    admin: Client,
    alice: Client,
    bob: Client,
    carol: Client,
    dave: Client,
    project: i64,
}

impl Team {
    async fn new() -> Self {
        let app = App::new();
        let mut admin = app.admin().await;
        let form = json!({
            "provider": "anthropic", "name": "Contract", "credentials": { "api_key": "good" },
        });
        admin.post("/api/admin/connections", form).await.ok();
        let mut alice = app.user(&mut admin, "alice").await;
        let bob = app.user(&mut admin, "bob").await;
        let carol = app.user(&mut admin, "carol").await;
        let dave = app.user(&mut admin, "dave").await;
        let form = json!({ "name": "Project", "instructions": "Max Morel decides." });
        let project = alice.post("/api/projects", form).await.ok()["id"]
            .as_i64()
            .unwrap();
        let mut team = Self {
            app,
            admin,
            alice,
            bob,
            carol,
            dave,
            project,
        };
        team.members(&["bob", "carol"]).await;
        team
    }

    async fn members(&mut self, names: &[&str]) {
        let members: Vec<Value> = names
            .iter()
            .map(|name| json!({ "username": name, "role": "use" }))
            .collect();
        let path = format!("/api/projects/{}/members", self.project);
        let body = json!({ "everyone": null, "members": members });
        self.alice.send(Method::PUT, &path, Some(body)).await.ok();
    }

    /// A conversation of `author` in the project.
    async fn private_chat(author: &mut Client, project: i64) -> String {
        let body = json!({ "project_id": project });
        let id = author.post(CONVERSATIONS, body).await.ok()["id"].clone();
        format!("{CONVERSATIONS}/{id}")
    }

    /// A conversation that Bob opened to the project.
    async fn bobs(&mut self) -> String {
        let chat = Self::private_chat(&mut self.bob, self.project).await;
        set_shared(&mut self.bob, &chat, true).await;
        chat
    }

    /// What the project shows to a user.
    async fn listed(user: &mut Client, project: i64) -> Value {
        user.get(&format!("/api/projects/{project}/chats"))
            .await
            .ok()
    }
}

async fn set_shared(user: &mut Client, chat: &str, shared: bool) {
    user.patch(chat, json!({ "shared": shared })).await.ok();
}

async fn ask(user: &mut Client, chat: &str, question: &str) -> Value {
    let body = json!({ "content": question });
    user.post(&format!("{chat}/messages"), body).await.ok()
}

/// Sends a message without waiting for its reply.
async fn post(user: &mut Client, chat: &str, question: &str) -> common::Answer {
    let body = json!({ "content": question, "wait": false });
    user.post(&format!("{chat}/messages"), body).await
}

async fn messages(user: &mut Client, chat: &str) -> Vec<Value> {
    let messages = user.get(&format!("{chat}/messages")).await.ok();
    messages.as_array().unwrap().clone()
}

/// An open stream, read event by event.
struct Stream {
    body: Body,
    read: String,
}

#[derive(Debug, Clone)]
struct Event {
    name: String,
    id: i64,
    data: Value,
}

impl Stream {
    async fn open(user: &Client, chat: &str, after: i64) -> Self {
        let path = format!("{chat}/events?after={after}");
        Self {
            body: user.open(Method::GET, &path, Value::Null).await,
            read: String::new(),
        }
    }

    /// `None` at the end of the stream.
    async fn next(&mut self) -> Option<Event> {
        loop {
            if let Some((event, rest)) = self.read.split_once("\n\n") {
                let mut parsed = Event {
                    name: String::new(),
                    id: 0,
                    data: Value::Null,
                };
                for line in event.lines() {
                    if let Some((field, value)) = line.split_once(": ") {
                        match field {
                            "event" => parsed.name = value.into(),
                            "id" => parsed.id = value.parse().unwrap(),
                            "data" => parsed.data = serde_json::from_str(value).unwrap(),
                            _ => {}
                        }
                    }
                }
                self.read = rest.to_owned();
                if parsed.name.is_empty() {
                    continue;
                }
                return Some(parsed);
            }
            let frame = timeout(Duration::from_secs(10), self.body.frame())
                .await
                .expect("nothing came")?;
            let frame = frame.unwrap().into_data().unwrap();
            self.read.push_str(std::str::from_utf8(&frame).unwrap());
        }
    }

    /// The next event with this name.
    async fn event(&mut self, name: &str) -> Event {
        loop {
            let event = self.next().await.expect("the stream ended");
            if event.name == name {
                return event;
            }
        }
    }

    async fn message(&mut self, role: &str) -> Event {
        loop {
            let event = self.event("message").await;
            if event.data["role"] == role {
                return event;
            }
        }
    }

    /// Everything that still comes until the end of the stream.
    async fn rest(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some(event) = self.next().await {
            events.push(event);
        }
        events
    }
}

#[tokio::test]
async fn private_until_its_author_opens_it_and_again_once_closed() {
    let mut team = Team::new().await;
    let project = team.project;
    let chat = Team::private_chat(&mut team.bob, project).await;
    ask(&mut team.bob, &chat, "Zoé Lebrun is ill.").await;
    assert_eq!(Team::listed(&mut team.alice, project).await, json!([]));
    for other in [&mut team.alice, &mut team.carol, &mut team.admin] {
        other.get(&format!("{chat}/messages")).await.refused(404);
        let body = json!({ "shared": true });
        assert_eq!(other.patch(&chat, body).await.refused(404), "not_found");
    }

    set_shared(&mut team.bob, &chat, true).await;
    let listed = Team::listed(&mut team.alice, project).await;
    assert_eq!(listed[0]["title"], "Zoé Lebrun is ill.");
    assert_eq!(listed[0]["author"], "bob");
    assert_eq!(listed[0]["shared"], true);
    // With the real values, those from before included.
    let read = messages(&mut team.carol, &chat).await;
    assert_eq!(read[0]["content"], "Zoé Lebrun is ill.");
    assert_eq!(read[0]["author"], "bob");
    assert!(read[1]["content"].as_str().unwrap().contains("Zoé Lebrun"));
    let answer = ask(&mut team.carol, &chat, "Since when?").await;
    assert!(answer["assistant_message"]
        .as_str()
        .unwrap()
        .ends_with("Since when?"));
    let read = messages(&mut team.bob, &chat).await;
    let authors: Vec<&Value> = read.iter().map(|message| &message["author"]).collect();
    assert_eq!(authors, ["bob", "bob", "carol", "carol"]);

    // Out of reach for whoever is not in the project, administrator included.
    for other in [&mut team.dave, &mut team.admin] {
        for (method, path) in [
            (Method::GET, "/messages"),
            (Method::GET, "/events"),
            (Method::POST, "/messages"),
            (Method::POST, "/messages/stream"),
            (Method::POST, "/anonymize-preview"),
            (Method::POST, "/stop"),
            (Method::POST, "/typing"),
        ] {
            let body = (method == Method::POST).then(|| json!({ "content": "x" }));
            let answer = other.send(method, &format!("{chat}{path}"), body).await;
            assert_eq!(answer.refused(404), "not_found", "{path}");
        }
    }

    // A member neither renames, nor moves, nor closes, nor deletes it.
    for change in [
        json!({ "title": "x" }),
        json!({ "shared": false }),
        json!({ "project_id": null }),
        json!({ "favorite": true }),
    ] {
        let refused = team.carol.patch(&chat, change).await.refused(403);
        assert_eq!(refused, "not_allowed");
    }
    team.carol.delete(&chat).await.refused(403);

    set_shared(&mut team.bob, &chat, false).await;
    team.carol
        .get(&format!("{chat}/messages"))
        .await
        .refused(404);
    assert_eq!(Team::listed(&mut team.carol, project).await, json!([]));
    assert_eq!(messages(&mut team.bob, &chat).await.len(), 4);
}

#[tokio::test]
async fn only_a_project_open_to_others_has_shared_conversations() {
    let mut team = Team::new().await;
    let shared = || json!({ "shared": true });
    let alone = team.bob.post(CONVERSATIONS, json!({})).await.ok()["id"].clone();
    let alone = format!("{CONVERSATIONS}/{alone}");
    let refused = team.bob.patch(&alone, shared()).await.refused(409);
    assert_eq!(refused, "project_not_shared");

    let chat = team.bobs().await;
    // What several people read stays there.
    let out = json!({ "project_id": null });
    let refused = team.bob.patch(&chat, out.clone()).await.refused(409);
    assert_eq!(refused, "conversation_shared");
    ask(&mut team.carol, &chat, "Hello").await;
    set_shared(&mut team.bob, &chat, false).await;
    let form = json!({ "name": "Elsewhere" });
    let other = team.bob.post("/api/projects", form).await.ok()["id"].clone();
    let into = json!({ "project_id": other });
    let refused = team.bob.patch(&chat, into).await.refused(409);
    assert_eq!(refused, "conversation_shared", "Carol wrote in it");
    team.bob.patch(&chat, out).await.ok();

    team.members(&[]).await;
    let chat = Team::private_chat(&mut team.alice, team.project).await;
    let refused = team.alice.patch(&chat, shared()).await.refused(409);
    assert_eq!(refused, "project_not_shared");
}

#[tokio::test]
async fn members_follow_the_messages_and_the_reply_live() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let mut alice = Stream::open(&team.alice, &chat, 0).await;
    let head = alice.event("conversation").await.data;
    assert_eq!(
        (&head["shared"], &head["keeper"], &head["author"]),
        (&json!(true), &json!(false), &json!("bob"))
    );
    alice.event("ready").await;

    team.bob
        .post(&format!("{chat}/typing"), json!({}))
        .await
        .ok();
    assert_eq!(alice.event("typing").await.data, json!(["bob"]));
    let sent = post(&mut team.bob, &chat, "Zoé Lebrun SLOW").await.ok();
    let question = alice.event("message").await;
    assert_eq!(question.data["content"], "Zoé Lebrun SLOW");
    assert_eq!(question.data["author"], "bob");
    assert_eq!(question.data["id"], sent["id"]);
    let start = alice.event("writing").await.data;
    assert_eq!(start["asker"], "bob");
    let mut text = start["text"].as_str().unwrap().to_owned();
    while !text.ends_with("SLOW") {
        let more = alice.event("writing").await.data;
        text.push_str(more["more"].as_str().unwrap());
    }
    // With the real values, and the author that the model was told.
    assert!(text.contains("Zoé Lebrun"), "{text}");

    // Somebody who comes later gets the reply from its start.
    let mut carol = Stream::open(&team.carol, &chat, 0).await;
    assert_eq!(carol.event("writing").await.data["text"], text);

    // Stopped by its asker: what was received stays, for everybody.
    team.bob.post(&format!("{chat}/stop"), json!({})).await.ok();
    for stream in [&mut alice, &mut carol] {
        let reply = stream.message("assistant").await;
        assert_eq!(reply.data["content"], text);
        assert_eq!(reply.data["author"], "bob");
        assert_eq!(stream.event("writing").await.data, Value::Null);
    }
    // A new title comes too.
    team.bob.patch(&chat, json!({ "title": "New" })).await.ok();
    assert_eq!(alice.event("conversation").await.data["title"], "New");
}

#[tokio::test]
async fn coming_back_loses_nothing_and_repeats_nothing() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    ask(&mut team.bob, &chat, "one").await;
    let mut stream = Stream::open(&team.alice, &chat, 0).await;
    let first = stream.message("user").await;
    let second = stream.message("assistant").await;
    drop(stream);
    ask(&mut team.carol, &chat, "two").await;
    ask(&mut team.bob, &chat, "three").await;

    // From the last one received, by the address or by the header.
    let all = messages(&mut team.alice, &chat).await;
    let ids = |from: usize| -> Vec<Value> { all[from..].iter().map(|m| m["id"].clone()).collect() };
    let browser = team
        .alice
        .clone()
        .header("last-event-id", &second.id.to_string());
    for (reader, after, from) in [
        (&team.alice, second.id, 2),
        (&team.alice, first.id, 1),
        (&browser, 0, 2),
    ] {
        let mut stream = Stream::open(reader, &chat, after).await;
        let mut got = Vec::new();
        loop {
            let event = stream.next().await.unwrap();
            match event.name.as_str() {
                "message" => got.push(event.data["id"].clone()),
                "ready" => break,
                _ => {}
            }
        }
        assert_eq!(got, ids(from));
    }
}

#[tokio::test]
async fn one_reply_at_a_time_and_who_may_stop_it() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    post(&mut team.carol, &chat, "SLOW").await.ok();
    let refused = post(&mut team.alice, &chat, "Me too").await.refused(409);
    assert_eq!(refused, "reply_in_progress");
    assert_eq!(messages(&mut team.alice, &chat).await.len(), 1, "not kept");
    let body = json!({ "shared": true });
    let refused = team.bob.patch(&chat, body).await.refused(409);
    assert_eq!(refused, "reply_in_progress");

    let stop = format!("{chat}/stop");
    let refused = team.alice.post(&stop, json!({})).await.refused(403);
    assert_eq!(refused, "not_allowed", "neither asked nor opened it");
    // The author of the conversation may. The next message goes at once.
    team.bob.post(&stop, json!({})).await.ok();
    ask(&mut team.alice, &chat, "Me too").await;
    post(&mut team.carol, &chat, "SLOW").await.ok();
    team.carol.post(&stop, json!({})).await.ok();
    ask(&mut team.alice, &chat, "Again").await;
    team.alice.post(&stop, json!({})).await.ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_several_messages_at_the_same_time_one_goes() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let senders = [&team.alice, &team.bob, &team.carol, &team.bob];
    let sent = senders.map(|user| {
        let (mut user, chat) = (user.clone(), chat.clone());
        tokio::spawn(async move { post(&mut user, &chat, "SLOW").await.status.as_u16() })
    });
    let mut statuses = Vec::new();
    for sent in sent {
        statuses.push(sent.await.unwrap());
    }
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409, 409, 409]);
    assert_eq!(messages(&mut team.bob, &chat).await.len(), 1);
}

#[tokio::test]
async fn the_model_knows_who_speaks_by_a_token() {
    let mut team = Team::new().await;
    let chat = Team::private_chat(&mut team.bob, team.project).await;
    ask(&mut team.bob, &chat, "alone").await;
    assert!(!team.app.ai.last().turns[0].contains("From"), "one person");

    set_shared(&mut team.bob, &chat, true).await;
    let answer = ask(&mut team.carol, &chat, "bob, what about Max Morel?").await;
    let seen = team.app.ai.last();
    let sent = format!("{}{:?}", seen.system, seen.turns);
    for name in ["bob", "carol", "alice", "Max Morel"] {
        assert!(!sent.contains(name), "{name} in {sent}");
    }
    // Max Morel is in the instructions, which come first.
    assert_eq!(seen.turns[0], "[From <PERSON_2>]\nalone");
    assert_eq!(
        seen.turns[2],
        "[From <PERSON_3>]\n<PERSON_2>, what about <PERSON_1>?"
    );
    assert!(seen.system.contains("who wrote it"));
    assert_eq!(answer["author_anonymized"], "<PERSON_3>");
    let read = messages(&mut team.bob, &chat).await;
    assert_eq!(read[2]["author_anonymized"], "<PERSON_3>");
    // The preview shows the same.
    let preview = format!("{chat}/anonymize-preview");
    let preview = team
        .bob
        .post(&preview, json!({ "content": "hi carol" }))
        .await;
    let preview = preview.ok();
    assert_eq!(preview["anonymized"], "hi <PERSON_3>");
    assert_eq!(preview["author_anonymized"], "<PERSON_2>");

    // Even in clear, and even where names of persons are not masked.
    let off = json!({ "disabled": ["PERSON"] });
    let policy = team
        .admin
        .post("/api/admin/entity-settings", off.clone())
        .await;
    assert!(policy.status.is_success(), "{}", policy.text());
    let body = json!({ "content": "open text", "anonymize": false });
    let path = format!("{chat}/messages");
    team.alice.post(&path, body).await.ok();
    let turns = team.app.ai.last().turns;
    assert!(turns.last().unwrap().starts_with("[From <PERSON_"));
    assert!(!format!("{turns:?}").contains("alice"));
}

#[tokio::test]
async fn one_mapping_and_nothing_from_elsewhere() {
    let mut team = Team::new().await;
    // Carol has a value in a conversation of her own.
    let own = Team::private_chat(&mut team.carol, team.project).await;
    ask(&mut team.carol, &own, "alice.martin@example.com").await;
    let chat = team.bobs().await;
    ask(&mut team.bob, &chat, "Zoé Lebrun").await;
    let reply = ask(
        &mut team.carol,
        &chat,
        "[[EMAIL_ADDRESS_1]] and [[PERSON_1]]",
    )
    .await;
    let reply = reply["assistant_message"].as_str().unwrap();
    assert!(reply.contains("<EMAIL_ADDRESS_1>"), "unknown here: {reply}");
    // The same value has the same token whoever writes it.
    ask(&mut team.alice, &chat, "Zoé Lebrun again").await;
    let turns = team.app.ai.last().turns;
    let name = turns[0].rsplit('\n').next().unwrap();
    assert!(turns.last().unwrap().ends_with(&format!("{name} again")));
    // And hers does not learn anything from the shared one.
    let reply = ask(&mut team.carol, &own, "[[PERSON_3]] [[PERSON_4]]").await;
    let reply = reply["assistant_message"].as_str().unwrap();
    assert!(!reply.contains("Zoé") && !reply.contains("bob"), "{reply}");
}

#[tokio::test]
async fn terms_of_everybody_concerned_without_telling_whose() {
    let mut team = Team::new().await;
    let term = |word: &str, label: &str| json!({ "term": word, "label": label, "is_regex": false });
    let path = "/api/custom-terms";
    let company = team.admin.post(path, term("Acier", "PRODUCT")).await;
    let id = company.ok()["id"].clone();
    let deploy = format!("{path}/{id}/deploy");
    team.admin
        .post(&deploy, json!({ "scope": "all" }))
        .await
        .ok();
    team.alice
        .post(path, term("Aurore", "ALICE_SECRET"))
        .await
        .ok();
    team.bob.post(path, term("Boreal", "BOB_SECRET")).await.ok();
    team.carol
        .post(path, term("Corail", "CAROL_SECRET"))
        .await
        .ok();

    let chat = team.bobs().await;
    let words = "Acier Aurore Boreal Corail";
    ask(&mut team.bob, &chat, words).await;
    let sent = team.app.ai.last().turns[0].clone();
    // Of the company, of the owner of the project, and of the author. Those of
    // Carol, who did not write anything, are hers.
    assert!(sent.ends_with(" Corail"), "{sent}");
    for word in ["Acier", "Aurore", "Boreal"] {
        assert!(!sent.contains(word), "{word} in {sent}");
    }
    assert!(sent.contains("<PRODUCT_1>"));
    assert!(sent.contains("<CUSTOM_TERM_1> <CUSTOM_TERM_2>"), "{sent}");
    ask(&mut team.carol, &chat, "Corail Boreal").await;
    let sent = team.app.ai.last().turns.pop().unwrap();
    assert!(
        !sent.contains("Corail") && !sent.contains("Boreal"),
        "{sent}"
    );

    // No reader finds a label of somebody else.
    for reader in [&mut team.alice, &mut team.bob, &mut team.carol] {
        let read = format!("{:?}", messages(reader, &chat).await);
        assert!(!read.contains("SECRET"), "{read}");
    }
}

#[tokio::test]
async fn a_message_in_clear_is_marked_and_masked_again_by_the_next() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let body = json!({ "content": "Zoé Lebrun", "anonymize": false, "wait": false });
    let mut stream = Stream::open(&team.alice, &chat, 0).await;
    team.bob.post(&format!("{chat}/messages"), body).await.ok();
    let message = stream.message("user").await.data;
    assert_eq!(message["clear"], true);
    assert_eq!(message["author"], "bob");
    stream.message("assistant").await;
    ask(&mut team.carol, &chat, "And?").await;
    let turns = format!("{:?}", team.app.ai.last().turns);
    assert!(!turns.contains("Zoé"), "{turns}");
}

#[tokio::test]
async fn the_contract_is_the_one_of_the_author_and_never_personal() {
    let mut team = Team::new().await;
    let rule = json!({ "provider": "openai", "enabled": true, "groups": [] });
    let policy = json!({ "personal": [rule], "stored": "keep" });
    let path = "/api/admin/connection-policy";
    team.admin.post(path, policy).await.ok();
    let key = json!({ "api_key": "bob-fictitious-key" });
    team.bob.post("/api/account/openai/link", key).await.ok();

    let chat = Team::private_chat(&mut team.bob, team.project).await;
    let path = format!("{chat}/messages");
    let personal = json!({ "content": "Hello", "source": "personal", "provider": "openai" });
    let answer = team.bob.post(&path, personal.clone()).await.ok();
    assert_eq!(answer["source"], "personal");

    set_shared(&mut team.bob, &chat, true).await;
    let refused = team.bob.post(&path, personal.clone()).await.refused(403);
    assert_eq!(refused, "personal_in_shared");
    // Going on does not mean going on with it.
    let answer = ask(&mut team.bob, &chat, "Hello").await;
    assert_eq!(answer["source"], "company");
    assert_eq!(team.app.ai.last().key, "good");
    let answer = ask(&mut team.carol, &chat, "Hello").await;
    assert_eq!(answer["source"], "company");
    // Closed, it still holds the words of the others.
    set_shared(&mut team.bob, &chat, false).await;
    let refused = team.bob.post(&path, personal).await.refused(403);
    assert_eq!(refused, "personal_in_shared");
}

/// Everything that takes the right away ends the stream at once. The reply
/// that is being written goes on for the others, and for them only.
#[tokio::test]
async fn a_lost_right_closes_the_stream_at_once() {
    #[derive(Debug, Clone, Copy)]
    enum Loss {
        Removed,
        Left,
        Closed,
        Deleted,
        SharingOff,
        ProjectDeleted,
        Account,
        SignedOut,
        Password,
    }
    for loss in [
        Loss::Removed,
        Loss::Left,
        Loss::Closed,
        Loss::Deleted,
        Loss::SharingOff,
        Loss::ProjectDeleted,
        Loss::Account,
        Loss::SignedOut,
        Loss::Password,
    ] {
        let mut team = Team::new().await;
        let chat = team.bobs().await;
        let project = format!("/api/projects/{}", team.project);
        let mut carol = Stream::open(&team.carol, &chat, 0).await;
        carol.event("ready").await;
        post(&mut team.bob, &chat, "SLOW").await.ok();
        carol.event("writing").await;

        match loss {
            Loss::Removed => team.members(&["bob"]).await,
            Loss::Left => {
                let path = format!("{project}/leave");
                team.carol.clone().post(&path, json!({})).await.ok();
            }
            Loss::Closed => set_shared(&mut team.bob, &chat, false).await,
            Loss::Deleted => {
                team.bob.delete(&chat).await.ok();
            }
            Loss::SharingOff => {
                let rules = json!({ "sharing": false });
                team.admin
                    .post("/api/admin/projects-policy", rules)
                    .await
                    .ok();
            }
            Loss::ProjectDeleted => {
                team.alice.delete(&project).await.ok();
            }
            Loss::Account => {
                team.admin.delete("/api/admin/users/carol").await.ok();
            }
            Loss::SignedOut => {
                team.carol.clone().post("/api/logout", json!({})).await;
            }
            Loss::Password => {
                let body = json!({ "password": "fictitious-pass-2" });
                let path = "/api/admin/users/carol/password";
                team.admin.post(path, body).await.ok();
            }
        }
        // Only what was on its way: then the end, within the time of a check.
        let rest = timeout(Duration::from_secs(2), carol.rest()).await;
        let rest = rest.unwrap_or_else(|_| panic!("{loss:?}: still open"));
        assert!(
            rest.iter().all(|event| event.name == "writing"),
            "{loss:?}: {rest:?}"
        );
        let status = team.carol.get(&format!("{chat}/messages")).await.status;
        assert!(matches!(status.as_u16(), 401 | 404), "{loss:?}: {status}");
    }
}

/// A project can be given away while nothing may be shared: its owner was the
/// last one who could read.
#[tokio::test]
async fn a_project_given_away_closes_the_streams_of_who_gave_it() {
    let mut team = Team::new().await;
    let chat = Team::private_chat(&mut team.alice, team.project).await;
    set_shared(&mut team.alice, &chat, true).await;
    let rules = json!({ "sharing": false });
    team.admin
        .post("/api/admin/projects-policy", rules)
        .await
        .ok();
    let mut alice = Stream::open(&team.alice, &chat, 0).await;
    post(&mut team.alice, &chat, "SLOW").await.ok();
    alice.event("writing").await;
    let path = format!("/api/admin/projects/{}/owner", team.project);
    let given = json!({ "username": "dave" });
    team.admin.send(Method::PUT, &path, Some(given)).await.ok();
    let rest = timeout(Duration::from_secs(2), alice.rest()).await;
    assert!(rest.unwrap().iter().all(|event| event.name == "writing"));
    // The reply of who is out stops too, and the new owner reads what came.
    let mut dave = Stream::open(&team.dave, &chat, 0).await;
    dave.message("assistant").await;
    let title = json!({ "title": "Hers no more" });
    team.alice.patch(&chat, title.clone()).await.refused(404);
    team.dave.patch(&chat, title).await.ok();
}

/// The answer of a private conversation also brings what the project holds.
#[tokio::test]
async fn a_private_reply_ends_with_the_right_to_its_project() {
    let mut team = Team::new().await;
    let chat = Team::private_chat(&mut team.carol, team.project).await;
    let body = json!({ "content": "SLOW" });
    let path = format!("{chat}/messages/stream");
    let mut reply = team.carol.open(Method::POST, &path, body).await;
    reply.frame().await.unwrap().unwrap();
    let mut waiting = team.bob.clone();
    let other = Team::private_chat(&mut waiting, team.project).await;
    let waiting = tokio::spawn(async move {
        let body = json!({ "content": "SLOW" });
        waiting.post(&format!("{other}/messages"), body).await
    });
    while team.app.ai.seen().len() < 2 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    team.members(&[]).await;
    let end = async { while reply.frame().await.is_some() {} };
    timeout(Duration::from_secs(2), end).await.unwrap();
    let waited = timeout(Duration::from_secs(2), waiting).await.unwrap();
    waited.unwrap().refused(404);
    // What she already had stays hers.
    assert!(!messages(&mut team.carol, &chat).await.is_empty());
}

#[tokio::test]
async fn what_stays_when_people_go() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    ask(&mut team.bob, &chat, "Zoé Lebrun").await;
    ask(&mut team.carol, &chat, "Thanks").await;
    team.members(&["carol"]).await;

    // Bob wrote it, and reads nothing any more, his own words included.
    let mut bob = team.bob.clone();
    bob.get(&format!("{chat}/messages")).await.refused(404);
    assert_eq!(bob.get(CONVERSATIONS).await.ok(), json!([]));
    bob.delete(&chat).await.refused(404);
    // The others keep everything, real values included, and go on.
    let read = messages(&mut team.carol, &chat).await;
    assert_eq!(read[0]["content"], "Zoé Lebrun");
    assert_eq!(read[0]["author"], "bob");
    ask(&mut team.carol, &chat, "Zoé Lebrun?").await;
    // The owner of the project looks after it now.
    let title = json!({ "title": "Kept" });
    team.carol.patch(&chat, title.clone()).await.refused(403);
    team.alice.patch(&chat, title).await.ok();

    // Back in the project, back in the conversation.
    team.members(&["bob", "carol"]).await;
    assert_eq!(messages(&mut bob, &chat).await.len(), 6);

    // Without an account, the conversation goes to the owner of the project.
    team.admin.delete("/api/admin/users/bob").await.ok();
    let listed = Team::listed(&mut team.carol, team.project).await;
    assert_eq!(
        (&listed[0]["title"], &listed[0]["author"]),
        (&json!("Kept"), &json!("alice"))
    );
    let read = messages(&mut team.carol, &chat).await;
    assert_eq!(read[0]["author"], "bob", "his words stay his");
    ask(&mut team.carol, &chat, "Still there").await;
}

#[tokio::test]
async fn a_deleted_project_leaves_its_conversations_to_one_person() {
    let mut team = Team::new().await;
    let kept = team.bobs().await;
    ask(&mut team.carol, &kept, "Zoé Lebrun and Max Morel").await;
    let carols = Team::private_chat(&mut team.carol, team.project).await;
    set_shared(&mut team.carol, &carols, true).await;
    ask(&mut team.alice, &carols, "Hello").await;
    team.members(&["bob"]).await;
    let project = format!("/api/projects/{}", team.project);
    team.alice.delete(&project).await.ok();

    assert_eq!(messages(&mut team.bob, &kept).await.len(), 2);
    team.carol
        .get(&format!("{kept}/messages"))
        .await
        .refused(404);
    team.alice
        .get(&format!("{kept}/messages"))
        .await
        .refused(404);
    // Carol was out before: the owner of the project gets hers.
    assert_eq!(messages(&mut team.alice, &carols).await.len(), 2);
    team.carol
        .get(&format!("{carols}/messages"))
        .await
        .refused(404);
}

#[tokio::test]
async fn deleted_during_a_reply_nothing_is_left() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let mut bob = Stream::open(&team.bob, &chat, 0).await;
    post(&mut team.carol, &chat, "SLOW Zoé Lebrun").await.ok();
    bob.event("writing").await;
    team.bob.delete(&chat).await.ok();
    timeout(Duration::from_secs(2), bob.rest()).await.unwrap();
    assert_eq!(Team::listed(&mut team.carol, team.project).await, json!([]));
    // The place is free, and the server goes on.
    let chat = team.bobs().await;
    ask(&mut team.carol, &chat, "Hello").await;
}

#[tokio::test]
async fn an_asker_who_goes_takes_the_reply_nowhere() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let mut alice = Stream::open(&team.alice, &chat, 0).await;
    let body = json!({ "content": "SLOW question" });
    let path = format!("{chat}/messages/stream");
    let carol = team.carol.open(Method::POST, &path, body).await;
    alice.event("writing").await;
    // Closing the page does not stop what the others read.
    drop(carol);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let refused = post(&mut team.alice, &chat, "x").await.refused(409);
    assert_eq!(refused, "reply_in_progress");
    // Losing the project does: nobody works in the name of who is out.
    team.members(&["bob"]).await;
    let reply = alice.message("assistant").await.data;
    assert!(reply["content"]
        .as_str()
        .unwrap()
        .ends_with("SLOW question"));
    ask(&mut team.alice, &chat, "x").await;
}

#[tokio::test]
async fn two_tabs_of_one_account_see_the_same() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let mut tabs = [
        Stream::open(&team.bob, &chat, 0).await,
        Stream::open(&team.bob, &chat, 0).await,
    ];
    let mut second = team.app.visitor();
    second.sign_in("bob").await.ok();
    let mut phone = Stream::open(&second, &chat, 0).await;
    post(&mut team.bob, &chat, "Hello").await.ok();
    for tab in &mut tabs {
        let asked = tab.message("user").await;
        let reply = tab.message("assistant").await;
        assert!(asked.id < reply.id);
    }
    phone.message("assistant").await;
    // Signing out of one browser closes its streams and no other.
    team.bob.clone().post("/api/logout", json!({})).await;
    for tab in &mut tabs {
        timeout(Duration::from_secs(2), tab.rest()).await.unwrap();
    }
    post(&mut second, &chat, "Again").await.ok();
    phone.message("assistant").await;

    // The same in a private conversation, where one reply is written too.
    let own = Team::private_chat(&mut second, team.project).await;
    let mut tab = Stream::open(&second, &own, 0).await;
    let path = format!("{own}/messages/stream");
    let body = json!({ "content": "SLOW" });
    let asking = second.open(Method::POST, &path, body).await;
    tab.event("writing").await;
    let refused = post(&mut second.clone(), &own, "x").await.refused(409);
    assert_eq!(refused, "reply_in_progress");
    drop(asking);
    tab.message("assistant").await;
    ask(&mut second, &own, "x").await;
}

#[tokio::test]
async fn a_failure_is_for_the_one_who_asked() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let mut alice = Stream::open(&team.alice, &chat, 0).await;
    let mut bob = Stream::open(&team.bob, &chat, 0).await;
    post(&mut team.bob, &chat, "CUT").await.ok();
    let failed = bob.event("failed").await.data;
    assert!(failed["code"].is_string(), "{failed}");
    // Alice only sees that nothing is written any more.
    ask(&mut team.carol, &chat, "next").await;
    loop {
        let event = alice.next().await.unwrap();
        assert_ne!(event.name, "failed");
        if event.data["content"]
            .as_str()
            .is_some_and(|c| c.ends_with("next"))
            && event.data["role"] == "assistant"
        {
            break;
        }
    }
}

#[tokio::test]
async fn unread_is_what_the_others_wrote_since() {
    let mut team = Team::new().await;
    let project = team.project;
    let chat = team.bobs().await;
    ask(&mut team.bob, &chat, "one").await;
    let unread = |list: Value| list[0]["unread"].clone();
    assert_eq!(unread(Team::listed(&mut team.bob, project).await), false);
    assert_eq!(unread(Team::listed(&mut team.alice, project).await), true);
    let last = messages(&mut team.alice, &chat).await[1]["id"].clone();
    let read = format!("{chat}/read");
    team.alice.post(&read, json!({ "up_to": last })).await.ok();
    assert_eq!(unread(Team::listed(&mut team.alice, project).await), false);
    assert_eq!(unread(Team::listed(&mut team.carol, project).await), true);
    // An older message, or one that does not exist, changes nothing.
    team.alice.post(&read, json!({ "up_to": 0 })).await.ok();
    assert_eq!(unread(Team::listed(&mut team.alice, project).await), false);
    team.alice
        .post(&read, json!({ "up_to": 999_999 }))
        .await
        .ok();
    ask(&mut team.carol, &chat, "two").await;
    assert_eq!(unread(Team::listed(&mut team.alice, project).await), true);
    // Where one wrote shows in the list of all conversations too.
    assert_eq!(unread(team.bob.get(CONVERSATIONS).await.ok()), true);
    assert_eq!(unread(team.carol.get(CONVERSATIONS).await.ok()), false);
    assert_eq!(team.alice.get(CONVERSATIONS).await.ok(), json!([]));
}

#[tokio::test]
async fn streams_are_counted_and_given_back() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let mut open = Vec::new();
    for _ in 0..10 {
        open.push(Stream::open(&team.alice, &chat, 0).await);
    }
    let path = format!("{chat}/events");
    let refused = team.alice.get(&path).await.refused(429);
    assert_eq!(refused, "too_many_streams");
    Stream::open(&team.bob, &chat, 0).await.event("ready").await;
    open.clear();
    let again = async {
        while !team.alice.open_status(&path).await.is_success() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(2), again).await.unwrap();
}

/// A client that takes nothing keeps neither a seat nor what it missed.
#[tokio::test]
async fn a_slow_client_is_cut_and_comes_back_where_it_was() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let connection = tv_server::Connection::default();
    let closed = poll_fn(|context| connection.poll_cut(context));
    let mut slow = team.alice.clone();
    slow.connection = Some(connection.clone());
    let mut slow = Stream::open(&slow, &chat, 0).await;
    let ready = slow.event("ready").await;
    for question in ["one", "two", "three"] {
        ask(&mut team.bob, &chat, question).await;
    }
    // Not only its place: the connection itself is closed.
    timeout(Duration::from_secs(12), closed).await.unwrap();
    let mut last = ready.id;
    let mut got = 0;
    while let Some(event) = slow.next().await {
        last = event.id;
        got += usize::from(event.name == "message");
    }
    assert!(got < 6, "cut before the end: {got}");
    let mut back = Stream::open(&team.alice, &chat, last).await;
    while got < 6 {
        back.event("message").await;
        got += 1;
    }
    assert_eq!(back.next().await.unwrap().name, "ready");
}

fn secret_word(word: &str, label: &str) -> Value {
    json!({ "term": word, "label": label, "is_regex": false })
}

/// The database only ignores the case of the letters A to Z. The terms of
/// somebody are found under the name of their account as it is written.
#[tokio::test]
async fn the_terms_of_a_name_with_an_accent_are_applied() {
    let mut team = Team::new().await;
    let mut elodie = team.app.user(&mut team.admin, "Élodie").await;
    team.members(&["bob", "carol", "Élodie"]).await;
    let term = secret_word("Aurore", "ELODIE_SECRET");
    elodie.post("/api/custom-terms", term).await.ok();
    let chat = team.bobs().await;
    ask(&mut elodie, &chat, "Aurore").await;
    let sent = team.app.ai.last().turns.pop().unwrap();
    assert!(!sent.contains("Aurore"), "{sent}");
}

/// A name can be given again: nothing of the account that had it comes back.
#[tokio::test]
async fn a_new_account_gets_no_term_of_the_one_before() {
    let mut team = Team::new().await;
    let term = secret_word("Aurore", "DAVE_SECRET");
    team.dave.post("/api/custom-terms", term).await.ok();
    team.admin.delete("/api/admin/users/dave").await.ok();
    let mut dave = team.app.user(&mut team.admin, "dave").await;
    let terms = dave.get("/api/custom-terms").await.ok().to_string();
    assert!(!terms.contains("Aurore"), "{terms}");
}

/// Whoever may not open a conversation gets the same answer whatever happens
/// in it.
#[tokio::test]
async fn opening_what_is_not_yours_tells_nothing() {
    let mut team = Team::new().await;
    let chat = team.bobs().await;
    let open = json!({ "shared": true });
    team.dave.patch(&chat, open.clone()).await.refused(404);
    post(&mut team.bob, &chat, "SLOW").await.ok();
    team.dave.patch(&chat, open.clone()).await.refused(404);
    let refused = team.carol.patch(&chat, open).await.refused(403);
    assert_eq!(refused, "not_allowed");
}
