//! Somebody leaves the company, or a group: nothing of what they had open
//! works any more. A directory that does not answer is not a departure.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
mod ldap;

use std::time::Duration;

use axum::body::Body;
use axum::http::Method;
use common::mcp::FakeMcp;
use common::{App, Client};
use http_body_util::BodyExt;
use ldap::{Directory, Mode, SERVICE, SERVICE_PASSWORD, USER_PASSWORD};
use serde_json::{json, Value};
use tokio::time::timeout;
use tv_server::ImposedSettings;

const CARLA: &str = "uid=carla,ou=people,dc=example";
const SALES: &str = "cn=sales,ou=groups,dc=example";

struct Company {
    directory: Directory,
    app: App,
    admin: Client,
}

impl Company {
    async fn with(extra: Value) -> Self {
        let directory = Directory::start(Mode::Tls).await;
        let app = App::with(ImposedSettings {
            public_url: Some("https://veil.example.com".into()),
            ..ImposedSettings::default()
        });
        let mut form = json!({
            "LDAP_SERVER": format!("ldaps://localhost:{}", directory.port),
            "LDAP_BASE_DN": "dc=example",
            "LDAP_SEARCH_FILTER": "(uid={username})",
            "LDAP_BIND_DN": SERVICE,
            "LDAP_BIND_PASSWORD": SERVICE_PASSWORD,
        });
        for (name, value) in extra.as_object().unwrap() {
            form[name] = value.clone();
        }
        let mut admin = app.admin().await;
        admin.post("/api/admin/ldap-config", form).await.ok();
        let backend = json!({ "backend": "ldap" });
        admin.post("/api/admin/auth-backend", backend).await.ok();
        let contract = json!({
            "provider": "anthropic", "name": "Contract", "credentials": { "api_key": "good" },
        });
        admin.post("/api/admin/connections", contract).await.ok();
        Self {
            directory,
            app,
            admin,
        }
    }

    async fn new() -> Self {
        Self::with(json!({})).await
    }

    async fn sign_in(&self, name: &str) -> Client {
        let mut client = self.app.visitor();
        let body = json!({ "username": name, "password": USER_PASSWORD });
        client.post("/api/login", body).await.ok();
        client
    }

    async fn check(&self) {
        self.app.state.check_directory().await.unwrap();
    }

    /// Lets time pass for the accounts of the directory.
    fn age(&self, hours: u32) {
        let path = self.app.dir.path().join(tv_server::DATABASE);
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute(
            "UPDATE users SET confirmed_at = confirmed_at - ?1 * 3600 WHERE source = 'ldap'",
            [hours],
        )
        .unwrap();
    }

    async fn diagnosis(&mut self) -> Value {
        let health = self.admin.get("/api/admin/health").await.ok();
        let checks = health.as_array().unwrap().clone();
        let mut checks = checks.into_iter();
        checks
            .find(|check| check["id"] == "directory_accounts")
            .unwrap()
    }

    async fn events(&mut self) -> Vec<String> {
        let path = "/api/admin/audit-log?event=user.closed";
        let log = self.admin.get(path).await.ok();
        let target = |entry: &Value| entry["target"].as_str().unwrap().to_owned();
        log.as_array().unwrap().iter().map(target).collect()
    }
}

/// What the browser and the program of somebody get.
async fn access(browser: &mut Client, program: &mut Client) -> (u16, u16) {
    let page = browser.get("/api/account").await.status.as_u16();
    let text = json!({ "text": "hello" });
    let call = program.post("/api/v1/anonymize", text).await;
    (page, call.status.as_u16())
}

const OPEN: (u16, u16) = (200, 200);
const CLOSED: (u16, u16) = (401, 401);

async fn chat(user: &mut Client) -> String {
    let chat = user.post("/api/conversations", json!({})).await.ok();
    format!("/api/conversations/{}", chat["id"])
}

async fn ended(mut stream: Body) -> bool {
    let rest = async { while let Some(Ok(_)) = stream.frame().await {} };
    timeout(Duration::from_secs(5), rest).await.is_ok()
}

#[tokio::test]
async fn somebody_who_left_the_directory_keeps_nothing() {
    let disabled = |directory: &Directory| directory.set(CARLA, "userAccountControl", "514");
    let gone = |directory: &Directory| directory.remove(CARLA);
    type Way<'a> = (&'a dyn Fn(&Directory), &'a str);
    let ways: [Way<'_>; 2] = [(&disabled, "carla (disabled)"), (&gone, "carla (gone)")];
    for (leave, written) in ways {
        let mut company = Company::new().await;
        let mut carla = company.sign_in("carla").await;
        let mut other = company.sign_in("denis").await;
        let mut program = carla.program().await;
        let chat = chat(&mut carla).await;
        let path = format!("{chat}/events");
        let stream = carla.open(Method::GET, &path, Value::Null).await;

        // Still there: nothing changes.
        company.check().await;
        assert_eq!(access(&mut carla, &mut program).await, OPEN);

        leave(&company.directory);
        company.check().await;
        assert!(ended(stream).await, "the stream goes on");
        assert_eq!(access(&mut carla, &mut program).await, CLOSED);
        let text = json!({ "text": "hello" });
        let refused = program.post("/api/v1/anonymize", text).await;
        assert_eq!(refused.refused(401), "account_closed");
        other.get("/api/account").await.ok();
        assert_eq!(company.events().await, [written]);
        // The directory does not let them in again.
        let body = json!({ "username": "carla", "password": USER_PASSWORD });
        let again = company.app.visitor().post("/api/login", body).await;
        assert!(!again.status.is_success());
        // Asked once: there is nothing left to close.
        company.check().await;
        assert_eq!(company.events().await.len(), 1);
    }
}

/// The directory gives every entry an identifier that is never used again:
/// a name given to somebody else is not the same person.
#[tokio::test]
async fn a_name_given_to_somebody_else_does_not_open_the_account_of_the_first() {
    for identifier in ["entryUUID", "objectGUID"] {
        let mut company = Company::new().await;
        company.directory.set(CARLA, identifier, "0b6f5e62-first");
        let mut carla = company.sign_in("carla").await;
        let mut program = carla.program().await;
        let chat = chat(&mut carla).await;
        company.check().await;
        assert_eq!(access(&mut carla, &mut program).await, OPEN);

        // She leaves, and her name goes to a newcomer between two checks.
        company.directory.remove(CARLA);
        let newcomer = [("uid", "carla"), (identifier, "7c1d9a40-second")];
        company.directory.add(CARLA, &newcomer);
        company.check().await;
        assert_eq!(access(&mut carla, &mut program).await, CLOSED);
        assert_eq!(company.events().await, ["carla (gone)"]);

        // The right password of the newcomer does not open her account.
        let body = json!({ "username": "carla", "password": USER_PASSWORD });
        let mut visitor = company.app.visitor();
        let refused = visitor.post("/api/login", body).await;
        assert_eq!(refused.status.as_u16(), 401, "{identifier}");
        let events = format!("{chat}/events");
        assert_eq!(visitor.get(&events).await.status.as_u16(), 401);

        // Once the administrator deleted it, the newcomer starts from nothing.
        company.admin.delete("/api/admin/users/carla").await.ok();
        let mut newcomer = company.sign_in("carla").await;
        newcomer.get("/api/account").await.ok();
        assert_eq!(newcomer.get(&events).await.status.as_u16(), 404);
    }
}

/// The same when nothing asks the directory between the two: the sign-in
/// itself sees that the person changed.
#[tokio::test]
async fn a_newcomer_with_the_name_of_a_leaver_closes_the_older_account() {
    let mut company = Company::new().await;
    company.directory.set(CARLA, "entryUUID", "0b6f5e62-first");
    let mut carla = company.sign_in("carla").await;
    let mut program = carla.program().await;
    company.directory.remove(CARLA);
    let newcomer = [("uid", "carla"), ("entryUUID", "7c1d9a40-second")];
    company.directory.add(CARLA, &newcomer);
    let body = json!({ "username": "carla", "password": USER_PASSWORD });
    let refused = company.app.visitor().post("/api/login", body).await;
    assert_eq!(refused.status.as_u16(), 401);
    assert_eq!(access(&mut carla, &mut program).await, CLOSED);
    assert_eq!(company.events().await, ["carla (gone)"]);
}

#[tokio::test]
async fn a_reply_stops_when_its_asker_leaves() {
    let company = Company::new().await;
    let mut carla = company.sign_in("carla").await;
    let body = json!({ "name": "Shared" });
    let project = carla.post("/api/projects", body).await.ok()["id"].clone();
    company.sign_in("denis").await;
    let members = json!({ "everyone": null, "members": [{ "username": "denis", "role": "use" }] });
    let path = format!("/api/projects/{project}/members");
    carla.send(Method::PUT, &path, Some(members)).await.ok();
    let body = json!({ "project_id": project });
    let chat = carla.post("/api/conversations", body).await.ok();
    let chat = format!("/api/conversations/{}", chat["id"]);
    carla.patch(&chat, json!({ "shared": true })).await.ok();
    let path = format!("{chat}/messages");
    let question = |text: &str| json!({ "content": text, "wait": false });
    // Its reply never ends by itself.
    carla.post(&path, question("SLOW")).await.ok();
    let busy = carla.post(&path, question("another")).await;
    assert_eq!(busy.status.as_u16(), 409, "{}", busy.text());

    company.directory.remove(CARLA);
    company.check().await;
    company.directory.add(CARLA, &[("uid", "carla")]);
    let mut carla = company.sign_in("carla").await;
    let free = async {
        while !carla
            .post(&path, question("another"))
            .await
            .status
            .is_success()
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(Duration::from_secs(5), free).await.unwrap();
}

#[tokio::test]
async fn who_leaves_the_group_leaves_and_may_come_back() {
    let mut company = Company::with(json!({ "LDAP_REQUIRE_GROUP_DN": SALES })).await;
    let mut carla = company.sign_in("carla").await;
    let mut program = carla.program().await;
    company.check().await;
    assert_eq!(access(&mut carla, &mut program).await, OPEN);
    company.directory.change(CARLA, Vec::clear);
    company.directory.set(CARLA, "uid", "carla");
    company.directory.change(SALES, Vec::clear);
    company.check().await;
    assert_eq!(access(&mut carla, &mut program).await, CLOSED);
    assert_eq!(company.events().await, ["carla (not_in_group)"]);

    // Back in the group: a new sign-in is needed, and the key works again.
    company.directory.set(CARLA, "memberOf", SALES);
    company.check().await;
    assert_eq!(access(&mut carla, &mut program).await, CLOSED);
    carla = company.sign_in("carla").await;
    assert_eq!(access(&mut carla, &mut program).await, OPEN);

    // Refused at the door while something is still open elsewhere.
    company.directory.change(CARLA, |attributes| {
        attributes.retain(|(name, _)| name != "memberOf");
    });
    let body = json!({ "username": "carla", "password": USER_PASSWORD });
    let refused = company.app.visitor().post("/api/login", body).await;
    assert!(!refused.status.is_success());
    assert_eq!(access(&mut carla, &mut program).await, CLOSED);
}

#[tokio::test]
async fn groups_follow_the_directory_without_a_new_sign_in() {
    let company = Company::new().await;
    let mut carla = company.sign_in("carla").await;
    company.directory.change(CARLA, |attributes| {
        attributes.retain(|(name, _)| name != "memberOf");
        attributes.push(("memberOf".into(), "cn=legal,ou=groups,dc=example".into()));
    });
    company.check().await;
    let groups = carla.get("/api/account").await.ok()["groups"].to_string();
    assert!(groups.contains("cn=legal"), "{groups}");
}

#[tokio::test]
async fn a_silent_directory_closes_nobody_before_the_limit() {
    let mut company = Company::with(json!({ "LDAP_MAX_SILENCE_HOURS": "6" })).await;
    let mut carla = company.sign_in("carla").await;
    let mut program = carla.program().await;
    let mut local = company.admin.clone();
    company.check().await;
    assert_eq!(company.diagnosis().await["code"], "ok");

    company.directory.fall_silent(true);
    company.check().await;
    assert_eq!(access(&mut carla, &mut program).await, OPEN);
    let diagnosis = company.diagnosis().await;
    assert_eq!(diagnosis["code"], "directory_silent");
    assert_eq!(diagnosis["state"], "warning");
    company.age(5);
    assert_eq!(access(&mut carla, &mut program).await, OPEN);
    company.age(2);
    assert_eq!(access(&mut carla, &mut program).await, CLOSED);
    // Nobody vouches for the administrator either, who is local.
    local.get("/api/account").await.ok();

    // It answers again: everything goes on without a new sign-in.
    company.directory.fall_silent(false);
    company.check().await;
    assert_eq!(access(&mut carla, &mut program).await, OPEN);
    assert_eq!(company.diagnosis().await["code"], "ok");
    assert!(company.events().await.is_empty());
}

#[tokio::test]
async fn a_whole_crowd_that_disappears_is_not_believed() {
    let mut company = Company::new().await;
    let mut people = Vec::new();
    for name in ["ana", "ben", "cleo", "dina", "eric"] {
        let dn = format!("uid={name},ou=people,dc=example");
        company.directory.add(&dn, &[("uid", name)]);
        people.push((dn, company.sign_in(name).await));
    }
    for (dn, _) in &people {
        company.directory.remove(dn);
    }
    company.check().await;
    for (_, person) in &mut people {
        person.get("/api/account").await.ok();
    }
    let diagnosis = company.diagnosis().await;
    assert_eq!(diagnosis["code"], "directory_doubtful");
    assert_eq!(diagnosis["about"][0], "5");
    // Believed or not, the limit applies.
    company.age(5);
    people[0].1.get("/api/account").await.refused(401);
}

/// Gives new identifiers to everybody, as a directory made again does.
fn made_again(directory: &Directory, names: &[&str]) {
    for name in names {
        directory.change(&dn(name), |attributes| {
            attributes.retain(|(attribute, _)| attribute != "entryUUID");
            attributes.push(("entryUUID".into(), format!("new-{name}")));
        });
    }
}

fn dn(name: &str) -> String {
    format!("uid={name},ou=people,dc=example")
}

/// Accounts that wait for the administrator: name, and closed before or not.
async fn waiting(company: &mut Company) -> Vec<(String, bool)> {
    let users = company.admin.get("/api/admin/users").await.ok();
    let users = users.as_array().unwrap().iter();
    let waits = users.filter(|user| !user["new_identifier"].is_null());
    waits
        .map(|user| {
            let late = user["new_identifier"]["closed_before"].as_bool().unwrap();
            (user["username"].as_str().unwrap().to_owned(), late)
        })
        .collect()
}

const SAME: &str = "/api/admin/users/same-person";

fn same(names: &[&str]) -> Value {
    let user = |name: &&str| json!({ "username": name, "id": format!("new-{name}") });
    json!({ "users": names.iter().map(user).collect::<Vec<_>>() })
}

/// The company makes its directory again: every identifier changes. Nobody
/// loses anything while the administrator is asked, nor afterwards.
#[tokio::test]
async fn a_directory_made_again_is_confirmed_for_everybody_at_once() {
    let mut company = Company::new().await;
    let names = ["ana", "ben", "cleo", "dina", "eric"];
    let mut people = Vec::new();
    for name in names {
        let old = format!("old-{name}");
        let entry = [("uid", name), ("entryUUID", old.as_str())];
        company.directory.add(&dn(name), &entry);
        people.push(company.sign_in(name).await);
    }
    // One has nothing open: the next sign-in would be the first news.
    people[4].post("/api/logout", json!({})).await.ok();
    // One left long ago, and a newcomer has her name in the new directory.
    company.directory.set(CARLA, "entryUUID", "old-carla");
    company.sign_in("carla").await;
    company.directory.remove(CARLA);
    company.check().await;
    assert_eq!(company.events().await, ["carla (gone)"]);
    company.directory.add(CARLA, &[("uid", "carla")]);

    made_again(&company.directory, &names);
    made_again(&company.directory, &["carla"]);
    company.check().await;
    for person in &mut people[..4] {
        person.get("/api/account").await.ok();
    }
    let diagnosis = company.diagnosis().await;
    assert_eq!(diagnosis["code"], "directory_renewed");
    assert_eq!(diagnosis["state"], "error");
    assert_eq!(diagnosis["about"][0], "5");
    let everybody = names.map(|name| (name.to_owned(), false));
    assert_eq!(waiting(&mut company).await, everybody);
    let body = json!({ "username": "carla", "password": USER_PASSWORD });
    let mut visitor = company.app.visitor();
    visitor.post("/api/login", body).await.refused(401);
    assert!(waiting(&mut company)
        .await
        .contains(&("carla".into(), true)));

    // Only an administrator says it, and only of what was shown.
    people[0].post(SAME, same(&names)).await.refused(403);
    let mut wrong = same(&names);
    wrong["users"][2]["id"] = json!("old-cleo");
    let answer = company.admin.post(SAME, wrong).await;
    assert_eq!(answer.refused(409), "directory_changed");
    assert_eq!(waiting(&mut company).await.len(), 6, "all or nobody");
    let nobody = company.admin.post(SAME, json!({ "users": [] })).await;
    assert_eq!(nobody.refused(400), "nobody_chosen");

    company.admin.post(SAME, same(&names)).await.ok();
    company.age(3);
    company.check().await;
    company.age(3);
    for person in &mut people[..4] {
        person.get("/api/account").await.ok();
    }
    company.sign_in("eric").await;
    assert_eq!(waiting(&mut company).await, [("carla".to_owned(), true)]);
    assert_eq!(company.events().await.len(), 1, "nobody else was closed");
    let path = "/api/admin/audit-log?event=user.same_person";
    let log = company.admin.get(path).await.ok();
    let mut told: Vec<_> = log.as_array().unwrap().iter().collect();
    told.sort_by_key(|entry| entry["target"].to_string());
    let told: Vec<_> = told.iter().map(|entry| &entry["target"]).collect();
    assert_eq!(told, names);
}

/// In a small company the accounts close first: the confirmation opens them
/// again, with their keys and their conversations.
#[tokio::test]
async fn a_closed_account_opens_again_once_confirmed() {
    let mut company = Company::new().await;
    company.directory.set(CARLA, "entryUUID", "old-carla");
    let mut carla = company.sign_in("carla").await;
    let mut program = carla.program().await;
    let chat = chat(&mut carla).await;
    made_again(&company.directory, &["carla"]);
    company.check().await;
    assert_eq!(access(&mut carla, &mut program).await, CLOSED);
    assert_eq!(waiting(&mut company).await, [("carla".to_owned(), false)]);
    assert_eq!(company.diagnosis().await["state"], "warning");

    company.admin.post(SAME, same(&["carla"])).await.ok();
    assert_eq!(company.diagnosis().await["code"], "ok");
    company.check().await;
    let mut carla = company.sign_in("carla").await;
    assert_eq!(access(&mut carla, &mut program).await, OPEN);
    carla.get(&format!("{chat}/messages")).await.ok();
    // Said once: the next change is asked again.
    let again = company.admin.post(SAME, same(&["carla"])).await;
    assert_eq!(again.refused(409), "directory_changed");
}

/// Three people or fewer: their departure is believed as long as the
/// directory still shows somebody.
#[tokio::test]
async fn a_directory_that_shows_nobody_closes_nobody() {
    let mut company = Company::new().await;
    let mut carla = company.sign_in("carla").await;
    let mut denis = company.sign_in("denis").await;
    let twins = [
        "uid=twin,ou=people,dc=example",
        "uid=twin,ou=old,dc=example",
    ];
    let denis_dn = dn("denis");
    let everybody = [CARLA, &denis_dn, twins[0], twins[1]];
    for dn in everybody {
        company.directory.remove(dn);
    }
    company.check().await;
    carla.get("/api/account").await.ok();
    denis.get("/api/account").await.ok();
    let diagnosis = company.diagnosis().await;
    assert_eq!(diagnosis["code"], "directory_doubtful");
    assert_eq!(diagnosis["about"][0], "2");
    // Believed or not, the limit applies.
    company.directory.add(&denis_dn, &[("uid", "denis")]);
    company.check().await;
    denis.get("/api/account").await.ok();
    carla.get("/api/account").await.refused(401);
    assert_eq!(company.events().await, ["carla (gone)"]);
}

/// A second entry with the same name is a mistake of the directory: it does
/// not put the person outside.
#[tokio::test]
async fn two_entries_of_one_name_close_nobody() {
    for identifier in [None, Some("old-carla")] {
        let mut company = Company::new().await;
        if let Some(id) = identifier {
            company.directory.set(CARLA, "entryUUID", id);
        }
        let mut carla = company.sign_in("carla").await;
        let mut program = carla.program().await;
        let other = "uid=carla,ou=old,dc=example";
        let entry = [("uid", "carla"), ("entryUUID", "another")];
        company.directory.add(other, &entry);
        company.check().await;
        assert_eq!(access(&mut carla, &mut program).await, OPEN);
        // With the identifier, it is known which one is the person.
        let code = if identifier.is_some() {
            "ok"
        } else {
            "directory_twins"
        };
        let diagnosis = company.diagnosis().await;
        assert_eq!(diagnosis["code"], code);
        if identifier.is_none() {
            assert_eq!(diagnosis["about"][0], "carla");
        }
        // Nobody vouches for the one that is not clear.
        company.age(5);
        company.check().await;
        let expected = if identifier.is_some() { OPEN } else { CLOSED };
        assert_eq!(access(&mut carla, &mut program).await, expected);
        assert!(company.events().await.is_empty());
        company.directory.remove(other);
        company.check().await;
        assert_eq!(access(&mut carla, &mut program).await, OPEN);
    }
}

#[tokio::test]
async fn without_a_read_account_the_limit_applies_and_is_told() {
    let template = "uid={username},ou=people,dc=example";
    let mut company = Company::with(json!({
        "LDAP_BIND_DN": "", "LDAP_BIND_PASSWORD": "", "LDAP_USER_DN_TEMPLATE": template,
    }))
    .await;
    let mut carla = company.sign_in("carla").await;
    let mut program = carla.program().await;
    company.check().await;
    assert_eq!(company.diagnosis().await["code"], "directory_no_reader");
    company.age(5);
    company.check().await;
    assert_eq!(access(&mut carla, &mut program).await, CLOSED);
}

#[tokio::test]
async fn the_connectors_of_a_leaver_are_revoked() {
    let mut company = Company::new().await;
    let server = FakeMcp::start().await;
    let form = json!({ "name": "Files", "url": server.url(), "auth": "oauth",
                       "private_hosts": ["127.0.0.1"] });
    let added = company.admin.post("/api/admin/connectors", form).await.ok();
    let path = format!("/api/admin/connectors/{}", added["id"]);
    let open = json!({ "enabled": true });
    company.admin.patch(&path, open).await.ok();
    let mut carla = company.sign_in("carla").await;
    let path = format!("/api/connectors/{}/connect", added["id"]);
    let started = carla.post(&path, json!({})).await.ok();
    let back = server.sign_in(started["url"].as_str().unwrap(), "carla");
    assert_eq!(carla.get(&back).await.status.as_u16(), 303);

    company.directory.remove(CARLA);
    company.check().await;
    let revoked = async {
        while server.lock().revoked.len() < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(5), revoked).await.unwrap();
    let path = company.app.dir.path().join(tv_server::DATABASE);
    let db = rusqlite::Connection::open(path).unwrap();
    let left: i64 = db
        .query_row("SELECT count(*) FROM connector_accounts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn the_server_asks_by_itself_and_at_once_after_a_change() {
    let mut company = Company::new().await;
    let mut carla = company.sign_in("carla").await;
    let running = tokio::spawn(company.app.state.clone().maintain());
    tokio::time::sleep(Duration::from_millis(300)).await;
    carla.get("/api/account").await.ok();
    let mut form = company.admin.get("/api/admin/ldap-config").await.ok();
    assert_eq!(form["LDAP_CHECK_MINUTES"], "5");
    assert_eq!(form["LDAP_MAX_SILENCE_HOURS"], "4");
    form["LDAP_REQUIRE_GROUP_DN"] = json!("cn=nobody,dc=example");
    company
        .admin
        .post("/api/admin/ldap-config", form.clone())
        .await
        .ok();
    let closed = async {
        while carla.get("/api/account").await.status.is_success() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(Duration::from_secs(5), closed).await.unwrap();
    running.abort();

    for (name, value) in [
        ("LDAP_CHECK_MINUTES", "0"),
        ("LDAP_CHECK_MINUTES", "often"),
        ("LDAP_CHECK_MINUTES", "200"),
        ("LDAP_MAX_SILENCE_HOURS", "1000"),
    ] {
        let mut form = form.clone();
        form[name] = json!(value);
        let answer = company.admin.post("/api/admin/ldap-config", form).await;
        assert_eq!(answer.refused(400), "invalid_delays", "{name} {value}");
    }
}

/// A database that an older version left, before the memory and after it:
/// the upgrade loses nobody, and nobody waits for an administrator.
#[tokio::test]
async fn older_databases_keep_everybody() {
    const MIGRATIONS: [&str; 6] = [
        include_str!("../src/store/migrations/0001_initial.sql"),
        include_str!("../src/store/migrations/0002_shared_conversations.sql"),
        include_str!("../src/store/migrations/0003_tools.sql"),
        include_str!("../src/store/migrations/0004_connectors.sql"),
        include_str!("../src/store/migrations/0005_leavers_and_lists.sql"),
        include_str!("../src/store/migrations/0006_memory.sql"),
    ];
    type Person = (String, String, Option<String>, Option<String>);
    let person = |name: &str, source: &str, closed: Option<&str>, id: Option<&str>| -> Person {
        let text = |text: Option<&str>| text.map(str::to_owned);
        (name.to_owned(), source.to_owned(), text(closed), text(id))
    };
    for version in [5, 6] {
        let dir = std::sync::Arc::new(tempfile::tempdir().unwrap());
        // The key of a server: a database is not opened without one.
        let other = App::new();
        let key = other.dir.path().join(tv_server::MASTER_KEY);
        std::fs::copy(key, dir.path().join(tv_server::MASTER_KEY)).unwrap();
        let path = dir.path().join(tv_server::DATABASE);
        let old = rusqlite::Connection::open(&path).unwrap();
        for migration in &MIGRATIONS[..version] {
            old.execute_batch(migration).unwrap();
        }
        old.pragma_update(None, "user_version", version as i64)
            .unwrap();
        old.execute_batch(
            "INSERT INTO users (username, source, role, password_hash, created_at)
                 VALUES ('root', 'local', 'admin', 'x', 1);
             INSERT INTO users (username, source, created_at, confirmed_at, directory_id)
                 VALUES ('carla', 'ldap', 1, 2, 'id-carla'), ('fred', 'ldap', 1, 2, NULL);
             INSERT INTO users (username, source, created_at, confirmed_at, directory_id, closed)
                 VALUES ('dan', 'ldap', 1, 2, 'id-dan', 'gone');
             INSERT INTO users (username, source, created_at, oidc_issuer, oidc_subject)
                 VALUES ('eve', 'oidc', 1, 'https://idp.example', 'eve');
             INSERT INTO web_sessions (token_hash, username, created_at, expires_at)
                 VALUES ('digest', 'carla', 1, 9e12);",
        )
        .unwrap();
        drop(old);

        let app = App::start(std::sync::Arc::clone(&dir), ImposedSettings::default());
        assert_eq!(app.state.setup_code(), None, "version {version}");
        let now = rusqlite::Connection::open(&path).unwrap();
        let read = |sql: &str| -> i64 { now.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(read("PRAGMA user_version"), 10);
        assert_eq!(read("SELECT count(*) FROM web_sessions"), 1);
        let waiting = "SELECT count(*) FROM users
            WHERE directory_new_id IS NOT NULL OR directory_new_late <> 0";
        assert_eq!(read(waiting), 0);
        let sql = "SELECT username, source, closed, directory_id FROM users ORDER BY username";
        let mut query = now.prepare(sql).unwrap();
        let people = query.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        });
        let people: Vec<Person> = people.unwrap().map(Result::unwrap).collect();
        let expected = [
            person("carla", "ldap", None, Some("id-carla")),
            person("dan", "ldap", Some("gone"), Some("id-dan")),
            person("eve", "oidc", None, None),
            person("fred", "ldap", None, None),
            person("root", "local", None, None),
        ];
        assert_eq!(people, expected, "version {version}");
        // The database as it was is kept beside.
        let kept = std::fs::read_dir(dir.path().join(tv_server::BACKUPS)).unwrap();
        let kept: Vec<String> = kept
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            matches!(&kept[..], [name] if name.ends_with(&format!("-v{version}.db"))),
            "{kept:?}"
        );
    }
}
