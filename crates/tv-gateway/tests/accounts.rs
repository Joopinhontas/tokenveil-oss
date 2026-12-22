//! Company and personal accounts: who pays, and which credential goes where.
#![allow(clippy::unwrap_used)]

mod support;

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};
use support::*;
use tv_core::{
    CompanyCredential, Credential, CredentialRequest, KeyVerifier, Outcome, OutgoingRequest,
    Refusal, RequestSigner, Secret, StoreError, UpstreamAuth, UpstreamCredentials,
};

fn key(user: &str) -> String {
    ["tvk", user, "0123456789abcdef"].join("_")
}

fn company_secret() -> String {
    ["sk", "company", "QmFzZTY0Q29tcGFueQ"].join("-")
}

fn own_secret() -> String {
    ["sk", "personal", "UGVyc29uYWxLZXkh"].join("-")
}

struct Keys;

impl KeyVerifier for Keys {
    fn verify(&self, candidate: &str) -> Result<Option<String>, StoreError> {
        let known = ["alice", "bob"].into_iter();
        Ok(known
            .filter(|user| key(user) == candidate)
            .map(str::to_owned)
            .next())
    }
}

type Answer = dyn Fn(&CredentialRequest<'_>) -> Result<Credential, StoreError> + Send + Sync;

/// A policy the test can change while the gateway runs.
#[derive(Clone)]
struct Policy(Arc<Mutex<Arc<Answer>>>);

impl Policy {
    fn new(
        answer: impl Fn(&CredentialRequest<'_>) -> Result<Credential, StoreError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self(Arc::new(Mutex::new(Arc::new(answer))))
    }

    fn change(&self, other: &Self) {
        let answer = Arc::clone(&other.0.lock().unwrap());
        *self.0.lock().unwrap() = answer;
    }

    /// The default of a company: its contract, and no personal account.
    fn company_only() -> Self {
        Self::new(|request| {
            Ok(if request.client_sent_own {
                Credential::Refused(Refusal::PersonalAccountsOff)
            } else {
                company(None)
            })
        })
    }

    fn personal_allowed() -> Self {
        Self::new(|request| {
            Ok(if request.client_sent_own {
                Credential::Personal(None)
            } else {
                company(None)
            })
        })
    }
}

impl UpstreamCredentials for Policy {
    fn resolve(&self, request: &CredentialRequest<'_>) -> Result<Credential, StoreError> {
        let answer = Arc::clone(&self.0.lock().unwrap());
        answer(request)
    }
}

fn company(base_url: Option<String>) -> Credential {
    Credential::Company(CompanyCredential {
        connection: "main".into(),
        base_url,
        auth: UpstreamAuth::Header {
            name: "x-api-key".into(),
            value: Secret::new(company_secret()),
        },
    })
}

async fn server(
    policy: Policy,
    respond: impl Fn(&Received) -> Response + Send + Sync + 'static,
) -> Setup {
    let options = Options {
        change: Box::new(move |state| state.with_accounts(Arc::new(Keys), Arc::new(policy))),
        ..Options::default()
    };
    gateway(options, respond).await
}

const MESSAGES: &str = "/anthropic/v1/messages";

fn question(text: &str) -> Value {
    json!({"model": "claude-opus-5-5", "max_tokens": 10, "messages": [{"role": "user", "content": text}]})
}

/// Status, then everything the client receives.
async fn send(
    setup: &Setup,
    path: &str,
    headers: &[(&str, String)],
    body: &Value,
) -> (StatusCode, String) {
    let mut request = setup
        .client
        .post(format!("{}{path}", setup.url))
        .header("session-id", uuid(1))
        .body(body.to_string());
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    // The gateway cuts a stream it cannot continue.
    let Ok(response) = request.send().await else {
        return (StatusCode::BAD_GATEWAY, String::new());
    };
    let (status, headers) = (response.status(), format!("{:?}", response.headers()));
    let body = response.text().await.unwrap_or_default();
    (status, headers + &body)
}

fn ok(_: &Received) -> Response {
    json_reply(&json!({"type": "message", "content": [{"type": "text", "text": "hi"}]}))
}

#[tokio::test]
async fn the_company_contract_replaces_whatever_the_client_sent() {
    let setup = server(Policy::company_only(), ok).await;
    let (key, own) = (key("alice"), own_secret());
    let bearer = |value: &str| format!("Bearer {value}");
    let accepted = [
        vec![("x-api-key", key.clone())],
        vec![("authorization", bearer(&key))],
        vec![("x-api-key", key.clone()), ("authorization", bearer(&key))],
        // Leftovers of a personal login.
        vec![("x-api-key", own.clone()), ("authorization", bearer(&key))],
        vec![("x-api-key", key.clone()), ("authorization", bearer(&own))],
        vec![
            ("x-api-key", key.clone()),
            ("openai-organization", "org-mine".into()),
        ],
        vec![("x-tokenveil-key", key.clone())],
        vec![
            ("x-tokenveil-key", key.clone()),
            ("authorization", bearer(&key)),
        ],
    ];
    for headers in accepted {
        let (status, _) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
        assert_eq!(status, StatusCode::OK, "{headers:?}");
        let got = setup.last();
        assert_eq!(got.headers["x-api-key"], company_secret());
        for private in [&key, &own, "org-mine"] {
            assert!(!got.everything().contains(private));
        }
    }
    assert_eq!(setup.log.0.lock().unwrap()[0].user, "alice");
}

#[tokio::test]
async fn a_refused_personal_account_never_falls_back_to_the_contract() {
    let setup = server(Policy::company_only(), ok).await;
    let headers = [
        ("x-tokenveil-key", key("alice")),
        ("x-api-key", own_secret()),
    ];
    let (status, reply) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(reply.contains("personal accounts are turned off"));
    assert!(reply.contains("invalid_request_error"));
    assert_eq!(setup.count(), 0);
    let reason = "personal_accounts_off".to_owned();
    assert_eq!(setup.outcomes(), [Outcome::Blocked { reason }]);
}

#[tokio::test]
async fn a_personal_account_goes_to_its_provider_without_the_key() {
    let refusing = |_: &Received| {
        let mut response = json_reply(&json!({"type": "error", "error": {"message": "expired"}}));
        *response.status_mut() = StatusCode::UNAUTHORIZED;
        response
    };
    let setup = server(Policy::personal_allowed(), refusing).await;
    let own = format!("Bearer {}", own_secret());
    let headers = [
        ("x-tokenveil-key", key("alice")),
        ("authorization", own.clone()),
    ];
    let (status, reply) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
    // The client must see this one: it has to renew its own login.
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(reply.contains("expired"));
    assert_eq!(setup.count(), 1, "retried on another account");
    let got = setup.last();
    assert_eq!(got.headers["authorization"], own);
    assert!(!got.everything().contains(&key("alice")));
    assert!(!got.everything().contains(&company_secret()));
}

#[tokio::test]
async fn a_change_of_policy_applies_to_the_next_request() {
    let policy = Policy::personal_allowed();
    let setup = server(policy.clone(), ok).await;
    let headers = [
        ("x-tokenveil-key", key("alice")),
        ("x-api-key", own_secret()),
    ];
    let (status, _) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
    assert_eq!(status, StatusCode::OK);
    policy.change(&Policy::company_only());
    let (status, _) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(setup.count(), 1);
}

#[tokio::test]
async fn the_company_credential_never_reaches_the_client() {
    let logs = Logs::start();
    let quoting: [fn(&Received) -> Response; 5] = [
        |_| {
            let mut response = json_reply(&json!({"error": {"message": company_secret()}}));
            *response.status_mut() = StatusCode::UNAUTHORIZED;
            response
        },
        |_| {
            let mut response = json_reply(&json!({"error": {"message": company_secret()}}));
            *response.status_mut() = StatusCode::BAD_REQUEST;
            response
        },
        |_| json_reply(&json!({"type": "message", "echo": company_secret()})),
        |_| {
            let event = json!({"type": "ping", "echo": company_secret()});
            stream_reply(format!("event: ping\ndata: {event}\n\n"))
        },
        |_| {
            let mut response = json_reply(&json!({"type": "message"}));
            let headers: &mut HeaderMap = response.headers_mut();
            headers.insert("x-echo", company_secret().parse().unwrap());
            headers.insert("anthropic-organization-id", "org-acme".parse().unwrap());
            response
        },
    ];
    for respond in quoting {
        let setup = server(Policy::company_only(), respond).await;
        let headers = [("x-api-key", key("alice"))];
        let (status, reply) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
        assert!(!reply.contains(&company_secret()), "{reply}");
        assert!(!reply.contains("org-acme"));
        // A client would drop its TokenVeil key.
        assert_ne!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(setup.count(), 1);
        assert!(!format!("{:?}", setup.log.0.lock().unwrap()).contains(&company_secret()));
    }
    let logs = logs.text();
    assert!(logs.contains("refused the credential"), "logs are recorded");
    for private in [company_secret(), key("alice")] {
        assert!(!logs.contains(&private));
    }
}

/// The client puts the pieces of a text together.
#[tokio::test]
async fn the_company_credential_is_found_across_events() {
    let setup = server(Policy::company_only(), |_| {
        let secret = company_secret();
        let (start, end) = secret.split_at(secret.len() - 3);
        let pieces = [format!("It is {start}"), end.to_owned(), " ok".to_owned()];
        let events = pieces.map(|piece| {
            let event = json!({"type": "content_block_delta", "index": 0,
                               "delta": {"type": "text_delta", "text": piece}});
            format!("event: content_block_delta\ndata: {event}\n\n")
        });
        stream_reply(events.concat())
    })
    .await;
    let headers = [("x-api-key", key("alice"))];
    let request = setup
        .client
        .post(format!("{}{MESSAGES}", setup.url))
        .header(headers[0].0, &headers[0].1)
        .body(question("hello").to_string());
    let mut got = Vec::new();
    if let Ok(mut response) = request.send().await {
        while let Ok(Some(chunk)) = response.chunk().await {
            got.extend_from_slice(&chunk);
        }
    }
    let got = String::from_utf8_lossy(&got).into_owned();
    assert!(!got.contains(&company_secret()[..12]), "{got}");
}

/// Packets cut a stream anywhere.
#[tokio::test]
async fn the_company_credential_is_found_across_packets() {
    let setup = server(Policy::company_only(), |_| {
        let secret = company_secret();
        let (start, end) = secret.split_at(secret.len() / 2);
        let (start, end) = (format!("event: {start}"), format!("{end}\ndata: {{}}\n\n"));
        let packets = futures_util::stream::unfold(0, move |turn| {
            let packet = [&start, &end].get(turn).map(|packet| (*packet).clone());
            async move {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                Some((Ok::<_, std::io::Error>(packet?), turn + 1))
            }
        });
        stream_reply(axum::body::Body::from_stream(packets))
    })
    .await;
    let request = setup
        .client
        .post(format!("{}/anthropic/v1/messages", setup.url))
        .header("x-api-key", key("alice"))
        .body(question("hello").to_string());
    let mut response = request.send().await.unwrap();
    let mut got = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        got.extend_from_slice(&chunk);
    }
    let got = String::from_utf8_lossy(&got).into_owned();
    assert!(!got.contains(&company_secret()), "{got}");
}

#[tokio::test]
async fn a_connection_can_have_its_own_address() {
    let (other, received) = provider(ok).await;
    let policy = Policy::new(move |_| Ok(company(Some(format!("{other}/tenant/v1/")))));
    let setup = server(policy.clone(), ok).await;
    let headers = [("authorization", format!("Bearer {}", key("alice")))];
    let body = json!({"model": "gpt-5.5", "input": "Hello"});
    let (status, _) = send(&setup, "/openai/v1/responses", &headers, &body).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(setup.count(), 0);
    assert_eq!(received.lock().unwrap()[0].uri, "/tenant/v1/responses");

    // An API key is of no use there, and must not go to that host.
    let (status, reply) = send(&setup, "/chatgpt/responses", &headers, &body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(reply.contains("/openai/v1"));

    let vertex = "https://europe-west1-aiplatform.googleapis.com/v1";
    policy.change(&Policy::new(|_| Ok(company(Some(vertex.into())))));
    let (status, reply) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(reply.contains("does not speak the format"), "{reply}");
    assert_eq!(setup.count() + received.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_signature_covers_the_bytes_that_leave() {
    struct Signer;
    impl RequestSigner for Signer {
        fn sign(&self, r: &OutgoingRequest<'_>) -> Result<Vec<(String, Secret)>, StoreError> {
            assert!(r.headers.iter().all(|(_, value)| !value.contains("tvk")));
            let seen = format!("{} {} {}", r.method, r.url.len(), r.body.len());
            Ok(vec![("authorization".into(), Secret::new(seen))])
        }
    }
    let policy = Policy::new(|_| {
        Ok(Credential::Company(CompanyCredential {
            connection: "signed".into(),
            base_url: None,
            auth: UpstreamAuth::Signed(Arc::new(Signer)),
        }))
    });
    let setup = server(policy, ok).await;
    let headers = [("x-api-key", key("alice"))];
    let (status, _) = send(&setup, MESSAGES, &headers, &question(&secrets()[0].1)).await;
    assert_eq!(status, StatusCode::OK);
    let got = setup.last();
    assert!(got.headers["authorization"]
        .to_str()
        .unwrap()
        .ends_with(&format!(" {}", got.body.len())));
}

#[tokio::test]
async fn unknown_keys_and_failures_block() {
    let setup = server(
        Policy::new(|_| Err(StoreError::Unavailable("down".into()))),
        ok,
    )
    .await;
    let cases = [
        (vec![], StatusCode::BAD_REQUEST),
        (vec![("x-api-key", own_secret())], StatusCode::BAD_REQUEST),
        (
            // A wrong key is not replaced by one found elsewhere.
            vec![
                ("x-tokenveil-key", "wrong".into()),
                ("x-api-key", key("alice")),
            ],
            StatusCode::BAD_REQUEST,
        ),
        (vec![("x-api-key", key("alice"))], StatusCode::BAD_REQUEST),
    ];
    for (headers, expected) in cases {
        let (status, reply) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
        assert_eq!(status, expected);
        assert!(!reply.contains(&own_secret()));
    }
    assert_eq!(setup.count(), 0);
    assert_eq!(setup.outcomes().len(), 4);
}

/// They ignore the setting that adds the TokenVeil key to a personal login.
#[tokio::test]
async fn an_old_claude_code_learns_why_its_login_is_refused() {
    let setup = server(Policy::personal_allowed(), ok).await;
    for (client, expected) in [
        ("claude-cli/2.1.285 (external, sdk-cli)", "2.1.341 or later"),
        ("another-client/1.0", "key is not valid"),
    ] {
        let headers = [
            ("authorization", format!("Bearer {}", own_secret())),
            ("user-agent", client.to_owned()),
        ];
        let (status, reply) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(reply.contains(expected), "{reply}");
        assert!(!reply.contains(&own_secret()));
    }
    assert_eq!(setup.count(), 0);
}

#[tokio::test]
async fn two_users_never_share_a_conversation() {
    let echo = |_: &Received| {
        json_reply(&json!({"type": "message", "content": [{"type": "text", "text": "<PERSON_1>"}]}))
    };
    let setup = server(Policy::company_only(), echo).await;
    let name = &secrets()[0].1;
    // Both announce the same conversation.
    let alice = [("x-api-key", key("alice"))];
    let bob = [("x-api-key", key("bob"))];
    let (_, reply) = send(&setup, MESSAGES, &alice, &question(name)).await;
    assert!(reply.contains(name), "{reply}");
    let (_, reply) = send(&setup, MESSAGES, &bob, &question("Who?")).await;
    assert!(!reply.contains(name));
    assert!(reply.contains("<PERSON_1>"));
}

#[tokio::test]
async fn a_single_developer_uses_his_own_credential() {
    let setup = gateway(Options::default(), |_| {
        Response::new(Body::from("not json at all"))
    })
    .await;
    let headers = [
        ("authorization", format!("Bearer {}", own_secret())),
        ("chatgpt-account-id", uuid(4)),
    ];
    let body = json!({"model": "gpt-5.5", "input": "Hello"});
    let (status, reply) = send(&setup, "/chatgpt/responses", &headers, &body).await;
    assert_eq!(status, StatusCode::OK);
    assert!(reply.ends_with("not json at all"));
    let got = setup.last();
    assert_eq!(got.headers["authorization"], headers[0].1);
    assert_eq!(got.headers["chatgpt-account-id"], headers[1].1);
}

#[tokio::test]
async fn the_setup_tool_learns_which_accounts_are_allowed() {
    let modes = |setup: &Setup, key: String| {
        let request = setup.client.get(format!("{}/modes", setup.url));
        async move {
            let reply = request.header("x-tokenveil-key", key).send().await.unwrap();
            (reply.status(), reply.text().await.unwrap())
        }
    };
    let policy = Policy::company_only();
    let setup = server(policy.clone(), ok).await;
    let allowed = |anthropic: &[&str], openai: &[&str]| {
        (
            StatusCode::OK,
            json!({"anthropic": anthropic, "openai": openai}).to_string(),
        )
    };
    let alice = || modes(&setup, key("alice"));
    assert_eq!(alice().await, allowed(&["company"], &["company"]));

    policy.change(&Policy::personal_allowed());
    let both = ["company", "personal"];
    assert_eq!(alice().await, allowed(&both, &both));

    // A Copilot contract only serves the chat.
    policy.change(&Policy::new(|request| {
        Ok(match (request.provider, request.client_sent_own) {
            ("anthropic", true) => Credential::Personal(None),
            ("openai", false) => company(Some("https://api.githubcopilot.com".into())),
            _ => Credential::Refused(Refusal::NotAllowed),
        })
    }));
    assert_eq!(alice().await, allowed(&["personal"], &[]));
    let headers = [("x-api-key", key("alice"))];
    let body = json!({"model": "gpt-5.5", "input": "Hello"});
    let (status, reply) = send(&setup, "/openai/v1/responses", &headers, &body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(reply.contains("Copilot"), "{reply}");

    let (status, reply) = modes(&setup, "wrong".into()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(reply.contains("not valid"));
    policy.change(&Policy::new(|_| {
        Err(StoreError::Unavailable("down".into()))
    }));
    assert_eq!(alice().await.0, StatusCode::BAD_REQUEST);
    assert_eq!(setup.count(), 0);

    let single = gateway(Options::default(), ok).await;
    let own = allowed(&["personal"], &["personal"]);
    assert_eq!(modes(&single, "any".into()).await, own);
}

/// Servers without authentication come with a word as their key.
#[tokio::test]
async fn a_word_as_credential_does_not_cut_replies() {
    let policy = Policy::new(|_| {
        Ok(Credential::Company(CompanyCredential {
            connection: "local".into(),
            base_url: None,
            auth: UpstreamAuth::Bearer(Secret::new("none")),
        }))
    });
    let setup = server(policy, |_| json_reply(&json!({"text": "none of them"}))).await;
    let headers = [("x-api-key", key("alice"))];
    let (status, reply) = send(&setup, MESSAGES, &headers, &question("Hello")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(reply.contains("none of them"));
}

#[tokio::test]
async fn tokens_are_reported_per_user_model_and_connection() {
    let stream = |events: &[Value]| {
        let lines = events.iter().map(|event| format!("data: {event}\n\n"));
        stream_reply(lines.collect::<String>())
    };
    let respond = move |received: &Received| match received.uri.as_str() {
        "/v1/messages" => stream(&[
            json!({"type": "message_start", "message": {"usage":
                {"input_tokens": 5, "cache_read_input_tokens": 100, "cache_creation_input_tokens": 20, "output_tokens": 1}}}),
            json!({"type": "message_delta", "usage": {"output_tokens": 30}}),
            json!({"type": "message_delta", "usage": {"output_tokens": 42}}),
        ]),
        "/v1/responses" => stream(&[json!({"type": "response.completed", "response": {"usage":
            {"input_tokens": 70, "input_tokens_details": {"cached_tokens": 60}, "output_tokens": 8}}})]),
        "/v1/chat/completions" => {
            json_reply(&json!({"usage": {"prompt_tokens": 9, "completion_tokens": 3}}))
        }
        // Counting is free.
        _ => json_reply(&json!({"input_tokens": 12})),
    };
    let usage = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&usage);
    let options = Options {
        change: Box::new(move |state| {
            let keys = Arc::new(Keys);
            state
                .with_accounts(keys, Arc::new(Policy::personal_allowed()))
                .with_usage(move |usage| log.lock().unwrap().push(usage))
        }),
        ..Options::default()
    };
    let setup = gateway(options, respond).await;
    let alice = [("x-api-key", key("alice"))];
    let bob = [("x-tokenveil-key", key("bob")), ("x-api-key", own_secret())];
    let openai = json!({"model": "gpt-5.5", "input": "Hello"});
    let count = format!("{MESSAGES}/count_tokens");
    send(&setup, &count, &alice, &question("Hello")).await;
    send(&setup, MESSAGES, &alice, &question("Hello")).await;
    send(&setup, "/openai/v1/responses", &alice, &openai).await;
    send(&setup, "/openai/v1/chat/completions", &bob, &openai).await;

    let reported = || usage.lock().unwrap().clone();
    while reported().len() < 3 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let mut got: Vec<_> = reported()
        .into_iter()
        .map(|u: tv_gateway::Usage| {
            let model = format!("{}/{}", u.provider, u.model);
            (u.user, model, u.connection, u.input_tokens, u.output_tokens)
        })
        .collect();
    got.sort();
    let main = Some("main".to_owned());
    let expected = [
        ("alice", "anthropic/claude-opus-5-5", main.clone(), 125, 42),
        ("alice", "openai/gpt-5.5", main, 70, 8),
        ("bob", "openai/gpt-5.5", None, 9, 3),
    ];
    let expected = expected.map(|(user, model, connection, input, output)| {
        (user.to_owned(), model.to_owned(), connection, input, output)
    });
    assert_eq!(got, expected);
}

/// The company server mounts the gateway next to its own pages.
#[tokio::test]
async fn the_gateway_works_under_a_prefix() {
    let (upstream, received) = provider(ok).await;
    let mut config = tv_gateway::GatewayConfig::default();
    let anthropic = tv_gateway::Provider::Anthropic;
    config.upstreams = config.upstreams.with(anthropic, &upstream).unwrap();
    let state = tv_gateway::GatewayState::new(
        Arc::new(KnownValues(secrets())),
        Arc::new(tv_core::MemoryStore::default()),
        Arc::new(Log::default()),
        config,
    );
    let app = axum::Router::new().nest("/gateway", tv_gateway::router(state.unwrap()));
    let url = serve(app).await;
    let client = reqwest::Client::new();
    let modes = client.get(format!("{url}/gateway/modes")).send().await;
    assert_eq!(modes.unwrap().status(), StatusCode::OK);
    let reply = client
        .post(format!("{url}/gateway{MESSAGES}"))
        .body(question(&secrets()[0].1).to_string())
        .send()
        .await;
    assert_eq!(reply.unwrap().status(), StatusCode::OK);
    let received = received.lock().unwrap();
    assert_eq!(received[0].uri, "/v1/messages");
    assert_clean(&received[0].everything(), "prefix");
}
