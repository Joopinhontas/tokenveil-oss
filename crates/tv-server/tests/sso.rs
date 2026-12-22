//! Single sign-on against a provider on a local port, honest or not.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Form, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use common::{Answer, App, Client};
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::{json, Value};
use url::Url;

const CONFIG: &str = "/api/admin/oidc-config";
const SECRET: &str = "client-fictitious";

struct Signer {
    kid: String,
    pair: EcdsaKeyPair,
}

impl Signer {
    fn new(kid: &str) -> Self {
        let random = SystemRandom::new();
        let curve = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let document = EcdsaKeyPair::generate_pkcs8(curve, &random).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(curve, document.as_ref(), &random).unwrap();
        Self {
            kid: kid.into(),
            pair,
        }
    }

    fn public(&self) -> Value {
        let point = self.pair.public_key().as_ref();
        let part = |bytes: &[u8]| URL_SAFE_NO_PAD.encode(bytes);
        json!({
            "kty": "EC", "crv": "P-256", "kid": self.kid, "use": "sig",
            "x": part(&point[1..33]), "y": part(&point[33..]),
        })
    }

    fn sign(&self, header: &Value, claims: &Value) -> String {
        let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let message = format!("{}.{}", part(header), part(claims));
        let signature = self
            .pair
            .sign(&SystemRandom::new(), message.as_bytes())
            .unwrap();
        format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature))
    }
}

struct Idp {
    issuer: String,
    inner: Mutex<Inner>,
}

struct Inner {
    signer: Signer,
    /// Keys shown in the key set.
    shown: Vec<Value>,
    /// Added to the claims of the next tokens.
    claims: Value,
    /// Replaces the header of the next tokens.
    header: Option<Value>,
    /// Code, then its challenge and nonce.
    codes: HashMap<String, (String, String)>,
    key_reads: usize,
}

impl Idp {
    async fn start() -> Arc<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let signer = Signer::new("one");
        let idp = Arc::new(Self {
            issuer: format!("http://{}/realm", listener.local_addr().unwrap()),
            inner: Mutex::new(Inner {
                shown: vec![json!({ "kty": "odd" }), signer.public()],
                signer,
                claims: json!({}),
                header: None,
                codes: HashMap::new(),
                key_reads: 0,
            }),
        });
        let router = Router::new()
            .route("/realm/.well-known/openid-configuration", get(discovery))
            .route(
                "/moved/.well-known/openid-configuration",
                get(|State(idp): Shared| async move {
                    let mut answer = discovery(State(idp)).await;
                    answer["issuer"] = json!("https://hidden-tenant.example");
                    answer
                }),
            )
            .route("/realm/keys", get(keys))
            .route("/realm/token", post(token))
            .route("/realm/me", get(me))
            .with_state(Arc::clone(&idp));
        tokio::spawn(async move { axum::serve(listener, router).await });
        idp
    }

    fn claims(&self, claims: Value) {
        self.inner.lock().unwrap().claims = claims;
    }

    /// What the sign-in page of the provider does: gives a code.
    fn consent(&self, departure: &str) -> HashMap<String, String> {
        let url = Url::parse(departure).unwrap();
        let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["client_id"], "veil");
        let mut inner = self.inner.lock().unwrap();
        let code = format!("code-{}", inner.codes.len());
        let pending = (query["code_challenge"].clone(), query["nonce"].clone());
        inner.codes.insert(code.clone(), pending);
        HashMap::from([
            ("state".into(), query["state"].clone()),
            ("code".into(), code),
        ])
    }
}

type Shared = State<Arc<Idp>>;

async fn discovery(State(idp): Shared) -> Json<Value> {
    let at = |path: &str| format!("{}/{path}", idp.issuer);
    Json(json!({
        "issuer": idp.issuer,
        "authorization_endpoint": at("authorize"),
        "token_endpoint": at("token"),
        "jwks_uri": at("keys"),
        "userinfo_endpoint": at("me"),
    }))
}

async fn keys(State(idp): Shared) -> Json<Value> {
    let mut inner = idp.inner.lock().unwrap();
    inner.key_reads += 1;
    Json(json!({ "keys": inner.shown }))
}

async fn token(
    State(idp): Shared,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let basic = format!("Basic {}", STANDARD.encode(format!("veil:{SECRET}")));
    if headers.get(header::AUTHORIZATION).unwrap() != basic.as_str() {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let mut inner = idp.inner.lock().unwrap();
    let (challenge, nonce) = inner.codes.get(&form["code"]).unwrap().clone();
    let digest = ring::digest::digest(&ring::digest::SHA256, form["code_verifier"].as_bytes());
    if URL_SAFE_NO_PAD.encode(digest) != challenge {
        return Err(StatusCode::BAD_REQUEST);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut claims = json!({
        "iss": idp.issuer, "aud": "veil", "sub": "subject-1", "nonce": nonce,
        "iat": now, "exp": now + 300, "preferred_username": "carla",
    });
    for (name, value) in inner.claims.as_object().unwrap() {
        claims[name] = value.clone();
    }
    let header = inner
        .header
        .take()
        .unwrap_or_else(|| json!({ "alg": "ES256", "kid": inner.signer.kid }));
    let id_token = inner.signer.sign(&header, &claims);
    Ok(Json(
        json!({ "id_token": id_token, "access_token": "opaque" }),
    ))
}

async fn me(State(idp): Shared) -> Json<Value> {
    let inner = idp.inner.lock().unwrap();
    let sub = inner.claims.get("me").cloned();
    Json(json!({ "sub": sub.unwrap_or(json!("subject-1")), "groups": ["staff"] }))
}

async fn ready(extra: Value) -> (App, Arc<Idp>, Client) {
    let idp = Idp::start().await;
    let app = App::new();
    let mut admin = app.admin().await;
    let mut config = json!({
        "enabled": true, "name": "Company", "issuer": idp.issuer,
        "client_id": "veil", "client_secret": SECRET,
    });
    for (name, value) in extra.as_object().unwrap() {
        config[name] = value.clone();
    }
    admin.post(CONFIG, config).await.ok();
    (app, idp, admin)
}

fn location(answer: &Answer) -> String {
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.text());
    answer.headers[header::LOCATION]
        .to_str()
        .unwrap()
        .to_owned()
}

fn path(query: &HashMap<String, String>) -> String {
    let query: Vec<String> = query.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("/api/auth/oidc/callback?{}", query.join("&"))
}

/// Goes through a sign-in. Returns the browser and where it ends up.
async fn sign_in(app: &App, idp: &Idp) -> (Client, String) {
    let mut browser = app.visitor();
    let departure = location(&browser.get("/api/auth/oidc/start").await);
    let back = idp.consent(&departure);
    let answer = browser.get(&path(&back)).await;
    let end = location(&answer);
    browser.cookie = session_cookie(&answer);
    (browser, end)
}

fn session_cookie(answer: &Answer) -> Option<String> {
    answer
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|cookie| cookie.to_str().unwrap().split(';').next().unwrap())
        .find(|cookie| cookie.starts_with("tokenveil_session="))
        .map(str::to_owned)
}

fn refused(code: &str) -> String {
    format!("/login?error={code}")
}

#[tokio::test]
async fn an_employee_signs_in_and_the_role_follows_the_group() {
    let (app, idp, mut admin) = ready(json!({ "admin_group": "it" })).await;
    let methods = app.visitor().get("/api/auth/methods").await.ok();
    assert_eq!(
        methods,
        json!({ "password": true, "oidc": { "name": "Company" } })
    );
    let shown = admin.get(CONFIG).await;
    assert!(!shown.text().contains(SECRET));

    // Groups come from the user information address here.
    let (mut carla, end) = sign_in(&app, &idp).await;
    assert_eq!(end, "/");
    assert_eq!(
        carla.get("/api/account").await.ok()["groups"],
        json!(["staff"])
    );
    carla.get("/api/admin/users").await.refused(403);

    // A new name at the provider still opens the same account.
    idp.claims(json!({ "preferred_username": "carla.new", "groups": ["it"] }));
    let (mut carla, _) = sign_in(&app, &idp).await;
    let users = carla.get("/api/admin/users").await.ok().to_string();
    assert!(users.contains("carla") && !users.contains("carla.new"));
    idp.claims(json!({ "groups": [] }));
    sign_in(&app, &idp).await;
    carla.get("/api/admin/users").await.refused(403);
}

#[tokio::test]
async fn forged_or_misplaced_tokens_are_refused() {
    let (app, idp, _) = ready(json!({})).await;
    for claims in [
        json!({ "iss": "https://evil.example" }),
        json!({ "aud": "another-application" }),
        json!({ "aud": ["veil", "another-application"] }),
        json!({ "azp": "another-application" }),
        json!({ "nonce": "replayed" }),
        json!({ "exp": 1_000 }),
        json!({ "exp": null }),
        json!({ "iat": 99_999_999_999_u64 }),
        json!({ "nbf": 99_999_999_999_u64 }),
        json!({ "sub": "" }),
        // The user information of somebody else.
        json!({ "me": "subject-2" }),
    ] {
        idp.claims(claims.clone());
        let (browser, end) = sign_in(&app, &idp).await;
        assert_eq!(end, refused("sso_invalid"), "{claims}");
        assert_eq!(browser.cookie, None);
    }
    idp.claims(json!({}));
    for header in [json!({ "alg": "none" }), json!({ "alg": "HS256" })] {
        idp.inner.lock().unwrap().header = Some(header);
        assert_eq!(sign_in(&app, &idp).await.1, refused("sso_invalid"));
    }
    // Right name of the key, wrong key.
    idp.inner.lock().unwrap().signer = Signer::new("one");
    assert_eq!(sign_in(&app, &idp).await.1, refused("sso_invalid"));
}

#[tokio::test]
async fn new_keys_are_read_once_and_not_at_every_forged_token() {
    let (app, idp, _) = ready(json!({})).await;
    assert_eq!(sign_in(&app, &idp).await.1, "/");
    {
        let mut inner = idp.inner.lock().unwrap();
        inner.signer = Signer::new("two");
        inner.shown = vec![inner.signer.public()];
    }
    assert_eq!(sign_in(&app, &idp).await.1, "/");
    let reads = idp.inner.lock().unwrap().key_reads;
    idp.inner.lock().unwrap().signer = Signer::new("forged");
    for _ in 0..3 {
        assert_eq!(sign_in(&app, &idp).await.1, refused("sso_invalid"));
    }
    assert_eq!(idp.inner.lock().unwrap().key_reads, reads);
}

#[tokio::test]
async fn a_state_works_once_and_in_one_browser() {
    let (app, idp, _) = ready(json!({})).await;
    let mut browser = app.visitor();
    let departure = location(&browser.get("/api/auth/oidc/start").await);
    let back = idp.consent(&departure);
    let cookie = browser.cookie.clone();

    // Caught by somebody else, who uses it up.
    let stolen = app.visitor().get(&path(&back)).await;
    assert_eq!(location(&stolen), refused("sso_expired"));
    assert_eq!(
        location(&browser.get(&path(&back)).await),
        refused("sso_expired")
    );

    browser.cookie = None;
    let departure = location(&browser.get("/api/auth/oidc/start").await);
    let back = idp.consent(&departure);
    assert_ne!(browser.cookie, cookie);
    let cookie = browser.cookie.clone();
    assert_eq!(location(&browser.get(&path(&back)).await), "/");
    browser.cookie = cookie;
    assert_eq!(
        location(&browser.get(&path(&back)).await),
        refused("sso_expired")
    );
}

#[tokio::test]
async fn an_existing_account_is_only_opened_after_a_link() {
    let (app, idp, mut admin) = ready(json!({})).await;
    let mut carla = app.user(&mut admin, "carla").await;
    assert_eq!(sign_in(&app, &idp).await.1, refused("name_taken"));

    let departure = carla.post("/api/auth/oidc/link", json!({})).await.ok();
    let back = idp.consent(departure["url"].as_str().unwrap());
    assert_eq!(location(&carla.get(&path(&back)).await), "/");
    let (mut again, end) = sign_in(&app, &idp).await;
    assert_eq!(end, "/");
    assert_eq!(again.get("/api/account").await.ok()["username"], "carla");
    // The password still works, and the identity cannot serve twice.
    let mut bob = app.user(&mut admin, "bob").await;
    let departure = bob.post("/api/auth/oidc/link", json!({})).await.ok();
    let back = idp.consent(departure["url"].as_str().unwrap());
    assert_eq!(
        location(&bob.get(&path(&back)).await),
        refused("already_linked")
    );
    app.visitor().sign_in("carla").await.ok();
}

#[tokio::test]
async fn access_can_be_limited() {
    let (app, idp, mut admin) = ready(json!({ "user_group": "veil-users" })).await;
    assert_eq!(sign_in(&app, &idp).await.1, refused("not_in_group"));
    let mut config = admin.get(CONFIG).await.ok();
    config["user_group"] = json!("");
    config["create_accounts"] = json!(false);
    admin.post(CONFIG, config.clone()).await.ok();
    assert_eq!(sign_in(&app, &idp).await.1, refused("no_account"));
    let path = "/api/admin/audit-log?event=session.open.refused";
    let log = admin.get(path).await.ok();
    let why = |i: usize| log[i]["target"].as_str().unwrap().to_owned();
    assert_eq!([why(0), why(1)], ["no_account", "not_in_group"]);
    // Anyone can open the address of return: nothing is written.
    let forged = "/api/auth/oidc/callback?state=x&code=y";
    app.visitor().get(forged).await;
    assert_eq!(admin.get(path).await.ok(), log);

    // The secret stays with its provider.
    config["issuer"] = json!("https://evil.example");
    let test = format!("{CONFIG}/test");
    assert_eq!(
        admin.post(&test, config.clone()).await.refused(400),
        "password_needed"
    );
    config["client_secret"] = json!("");
    let moved = idp.issuer.replace("/realm", "/moved");
    let nothing = idp.issuer.replace("/realm", "/nothing");
    for (issuer, code) in [
        ("http://sso.example", "sso_address_invalid"),
        ("http://127.0.0.1:1", "sso_unreachable"),
        (&nothing, "sso_wrong_answer"),
        (&moved, "sso_issuer_differs"),
    ] {
        config["issuer"] = json!(issuer);
        let answer = admin.post(&test, config.clone()).await;
        assert!(!answer.text().contains("hidden-tenant"));
        let answer = answer.ok();
        assert_eq!(
            (&answer["ok"], &answer["code"]),
            (&json!(false), &json!(code))
        );
    }
    config["issuer"] = json!(idp.issuer);
    assert_eq!(admin.post(&test, config.clone()).await.ok()["ok"], true);
    config["enabled"] = json!(false);
    admin.post(CONFIG, config).await.ok();
    let end = location(&app.visitor().get("/api/auth/oidc/start").await);
    assert_eq!(end, refused("sso_unavailable"));
}

/// Lets time pass for the sessions and the keys.
fn age(app: &App, hours: u32) {
    let path = app.dir.path().join(tv_server::DATABASE);
    let db = rusqlite::Connection::open(path).unwrap();
    for sql in [
        "UPDATE users SET confirmed_at = confirmed_at - ?1 * 3600",
        "UPDATE web_sessions SET created_at = created_at - ?1 * 3600",
    ] {
        db.execute(sql, [hours]).unwrap();
    }
}

async fn calls(program: &mut Client) -> Answer {
    let text = json!({ "text": "hello" });
    program.post("/api/v1/anonymize", text).await
}

/// The provider does not say that somebody left: without a new sign-in,
/// nothing lasts.
#[tokio::test]
async fn sessions_and_keys_end_without_a_new_sign_in() {
    let (app, idp, mut admin) = ready(json!({ "session_hours": 8, "key_days": 3 })).await;
    let (mut carla, _) = sign_in(&app, &idp).await;
    let mut program = carla.program().await;
    age(&app, 7);
    carla.get("/api/account").await.ok();
    age(&app, 2);
    carla.get("/api/account").await.refused(401);
    calls(&mut program).await.ok();
    age(&app, 3 * 24);
    assert_eq!(calls(&mut program).await.refused(401), "account_closed");
    let (mut carla, _) = sign_in(&app, &idp).await;
    carla.get("/api/account").await.ok();
    calls(&mut program).await.ok();

    // A shorter limit applies to what is open already.
    age(&app, 5);
    let mut config = admin.get(CONFIG).await.ok();
    assert_eq!(
        (&config["session_hours"], &config["key_days"]),
        (&json!(8), &json!(3))
    );
    config["session_hours"] = json!(4);
    admin.post(CONFIG, config.clone()).await.ok();
    carla.get("/api/account").await.refused(401);
    for (name, value) in [
        ("session_hours", 0),
        ("session_hours", 1000),
        ("key_days", 0),
    ] {
        let mut config = config.clone();
        config[name] = json!(value);
        assert_eq!(
            admin.post(CONFIG, config).await.refused(400),
            "invalid_delays"
        );
    }
}

#[tokio::test]
async fn who_comes_back_without_the_group_loses_what_was_open() {
    let (app, idp, mut admin) = ready(json!({ "user_group": "staff" })).await;
    let (mut carla, _) = sign_in(&app, &idp).await;
    let mut program = carla.program().await;
    calls(&mut program).await.ok();
    idp.claims(json!({ "groups": ["other"], "preferred_username": "carla" }));
    assert_eq!(sign_in(&app, &idp).await.1, refused("not_in_group"));
    carla.get("/api/account").await.refused(401);
    assert_eq!(calls(&mut program).await.refused(401), "account_closed");
    let log = admin
        .get("/api/admin/audit-log?event=user.closed")
        .await
        .ok();
    assert_eq!(log[0]["target"], "carla (not_in_group)");
}

impl Idp {
    /// What the provider sends when somebody signs out there.
    fn logout_token(&self, change: impl FnOnce(&mut Value)) -> String {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let mut claims = json!({
            "iss": self.issuer, "aud": "veil", "iat": now.as_secs(), "exp": now.as_secs() + 120,
            "jti": "one", "sub": "subject-1",
            "events": { "http://schemas.openid.net/event/backchannel-logout": {} },
        });
        change(&mut claims);
        let inner = self.inner.lock().unwrap();
        let header = json!({ "alg": "ES256", "kid": inner.signer.kid, "typ": "logout+jwt" });
        inner.signer.sign(&header, &claims)
    }
}

async fn logout(app: &App, token: &str) -> u16 {
    let mut provider = app.visitor();
    let request = axum::http::Request::post("/api/auth/oidc/logout")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(format!("logout_token={token}")))
        .unwrap();
    let (mut parts, body) = request.into_parts();
    let address: std::net::SocketAddr = "203.0.113.9:1000".parse().unwrap();
    parts.extensions.insert(axum::extract::ConnectInfo(address));
    let request = axum::http::Request::from_parts(parts, body);
    provider.dispatch(request).await.status.as_u16()
}

#[tokio::test]
async fn the_provider_can_close_the_sessions() {
    let (app, idp, mut admin) = ready(json!({})).await;
    idp.claims(json!({ "sid": "desk" }));
    let (mut desk, _) = sign_in(&app, &idp).await;
    idp.claims(json!({ "sid": "phone" }));
    let (mut phone, _) = sign_in(&app, &idp).await;
    let mut program = phone.program().await;

    // Forged, or made for something else.
    let wrong: [&dyn Fn(&mut Value); 6] = [
        &|claims| claims["aud"] = json!("other"),
        &|claims| claims["iss"] = json!("https://evil.example"),
        &|claims| claims["nonce"] = json!("n"),
        &|claims| claims["exp"] = json!(1000),
        &|claims| drop(claims.as_object_mut().unwrap().remove("events")),
        &|claims| claims["sub"] = json!(""),
    ];
    for change in wrong {
        assert_eq!(logout(&app, &idp.logout_token(change)).await, 400);
    }
    let token = idp.logout_token(|_| {});
    let (message, _) = token.rsplit_once('.').unwrap();
    assert_eq!(logout(&app, &format!("{message}.AAAA")).await, 400);
    assert_eq!(logout(&app, "").await, 400);
    desk.get("/api/account").await.ok();

    // One session, then everything of the person.
    let one = idp.logout_token(|claims| claims["sid"] = json!("desk"));
    assert_eq!(logout(&app, &one).await, 200);
    desk.get("/api/account").await.refused(401);
    phone.get("/api/account").await.ok();
    assert_eq!(logout(&app, &token).await, 200);
    phone.get("/api/account").await.refused(401);
    // A sign-out is not a departure: programs go on until the limit.
    calls(&mut program).await.ok();
    admin.get("/api/account").await.ok();

    // Sent again after a new sign-in, it closes nothing.
    let (mut again, _) = sign_in(&app, &idp).await;
    let older = idp.logout_token(|claims| {
        let sent = claims["iat"].as_u64().unwrap();
        claims["iat"] = json!(sent - 90);
    });
    assert_eq!(logout(&app, &older).await, 200);
    again.get("/api/account").await.ok();
    // The same message a second later, word for word, changes nothing either.
    assert_eq!(logout(&app, &token).await, 200);
    again.get("/api/account").await.ok();
    let new = idp.logout_token(|claims| claims["jti"] = json!("two"));
    assert_eq!(logout(&app, &new).await, 200);
    again.get("/api/account").await.refused(401);
}
