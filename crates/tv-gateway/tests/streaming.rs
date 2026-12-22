//! Restoration of replies: exact values for the user, stable history for the
//! provider, and no delay.
#![allow(clippy::unwrap_used)]

mod support;

use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::response::Response;
use futures_util::stream;
use serde_json::{json, Value};
use support::*;
use tokio::sync::mpsc;
use tv_core::MemoryStore;
use tv_gateway::InCommands;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Api {
    Messages,
    Responses,
    Chat,
}

const APIS: [Api; 3] = [Api::Messages, Api::Responses, Api::Chat];

/// Every secret, with text around them.
fn original() -> String {
    let secrets = secrets().into_iter().map(|(_, value)| value);
    format!("é {} <b> a < b", secrets.collect::<Vec<_>>().join(" / "))
}

/// A block of a reply, in pieces.
struct Reply {
    text: Vec<String>,
    /// Arguments of a tool that writes files, where the API has one.
    write: Vec<String>,
    /// Arguments of a shell.
    shell: Vec<String>,
}

/// The definition of a tool, as Claude Code sends it.
fn tool(name: &str, parameters: &[&str]) -> Value {
    let properties: serde_json::Map<_, _> = parameters
        .iter()
        .map(|name| ((*name).to_owned(), json!({"type": "string"})))
        .collect();
    json!({"name": name, "description": "A tool", "input_schema":
           {"type": "object", "properties": properties}})
}

impl Api {
    fn path(self) -> &'static str {
        match self {
            Self::Messages => "/anthropic/v1/messages",
            Self::Responses => "/openai/v1/responses",
            Self::Chat => "/openai/v1/chat/completions",
        }
    }

    fn request(self, text: &str) -> Value {
        match self {
            Self::Responses => json!({"model": "gpt-5.5", "stream": true, "input": text}),
            _ => json!({"model": "some-model-1", "stream": true, "max_tokens": 9,
                        "messages": [{"role": "user", "content": text}],
                        "tools": [tool("Write", &["file_path", "content"]),
                                  tool("Edit", &["file_path", "old_string", "new_string"])]}),
        }
    }

    /// The text of [`Api::request`], as received by the provider.
    fn asked(self, received: &Received) -> String {
        let body = received.json();
        let text = match self {
            Self::Responses => &body["input"],
            _ => &body["messages"][0]["content"],
        };
        text.as_str().unwrap().to_owned()
    }

    /// Arguments that write `text` to a file: a patch for Codex.
    fn writing(self, text: &str, escape_all: bool) -> String {
        match self {
            Self::Responses => text.to_owned(),
            _ => arguments("content", text, escape_all),
        }
    }

    fn reply(self, reply: &Reply) -> Vec<Value> {
        let Reply { text, write, shell } = reply;
        let mut out = Vec::new();
        match self {
            Self::Messages => {
                out.push(json!({"type": "message_start", "message": {"id": "msg_01", "type": "message",
                    "role": "assistant", "content": [], "usage": {"input_tokens": 7, "output_tokens": 1}}}));
                out.push(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}));
                out.push(json!({"type": "ping"}));
                for piece in text {
                    out.push(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": piece}}));
                }
                out.push(json!({"type": "content_block_stop", "index": 0}));
                for (index, name, pieces) in [(1, "Write", write), (2, "Bash", shell)] {
                    out.push(json!({"type": "content_block_start", "index": index, "content_block":
                        {"type": "tool_use", "id": format!("toolu_0{index}"), "name": name, "input": {}}}));
                    for piece in pieces {
                        out.push(json!({"type": "content_block_delta", "index": index,
                            "delta": {"type": "input_json_delta", "partial_json": piece}}));
                    }
                    out.push(json!({"type": "content_block_stop", "index": index}));
                }
                out.push(json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 42}}));
                out.push(json!({"type": "message_stop"}));
            }
            Self::Responses => {
                let message = json!({"type": "message", "id": "msg_01", "role": "assistant",
                    "content": [{"type": "output_text", "text": text.concat()}]});
                let patch = |input: &str| json!({"type": "custom_tool_call", "call_id": "call_01", "name": "apply_patch", "input": input});
                let exec = |arguments: &str| json!({"type": "function_call", "call_id": "call_02", "name": "exec_command", "arguments": arguments});
                out.push(json!({"type": "response.created", "response": {"id": "resp_01", "output": []}}));
                out.push(json!({"type": "response.output_item.added", "output_index": 0,
                    "item": {"type": "message", "id": "msg_01", "role": "assistant", "content": []}}));
                for piece in text {
                    out.push(json!({"type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": piece}));
                }
                out.push(json!({"type": "response.output_text.done", "output_index": 0, "content_index": 0, "text": text.concat()}));
                out.push(json!({"type": "response.output_item.done", "output_index": 0, "item": message}));
                out.push(json!({"type": "response.output_item.added", "output_index": 1, "item": patch("")}));
                for piece in write {
                    out.push(json!({"type": "response.custom_tool_call_input.delta", "output_index": 1, "delta": piece}));
                }
                out.push(json!({"type": "response.custom_tool_call_input.done", "output_index": 1, "input": write.concat()}));
                out.push(json!({"type": "response.output_item.done", "output_index": 1, "item": patch(&write.concat())}));
                out.push(json!({"type": "response.output_item.added", "output_index": 2, "item": exec("")}));
                for piece in shell {
                    out.push(json!({"type": "response.function_call_arguments.delta", "output_index": 2, "delta": piece}));
                }
                out.push(json!({"type": "response.function_call_arguments.done", "output_index": 2, "arguments": shell.concat()}));
                out.push(json!({"type": "response.output_item.done", "output_index": 2, "item": exec(&shell.concat())}));
                out.push(json!({"type": "response.completed", "response": {"id": "resp_01", "usage": {"output_tokens": 42},
                    "output": [message, patch(&write.concat()), exec(&shell.concat())]}}));
            }
            Self::Chat => {
                let chunk = |delta: Value, reason: Value| {
                    json!({"object": "chat.completion.chunk",
                        "choices": [{"index": 0, "delta": delta, "finish_reason": reason}]})
                };
                out.push(chunk(
                    json!({"role": "assistant", "content": ""}),
                    Value::Null,
                ));
                for piece in text {
                    out.push(chunk(json!({"content": piece}), Value::Null));
                }
                // No tool is known to only write files here.
                for piece in std::iter::once("").chain(shell.iter().map(String::as_str)) {
                    out.push(chunk(
                        json!({"tool_calls": [{"index": 1, "id": "call_02", "type": "function",
                        "function": {"name": "shell", "arguments": piece}}]}),
                        Value::Null,
                    ));
                }
                out.push(chunk(json!({}), "tool_calls".into()));
                out.push(json!({"object": "chat.completion.chunk", "choices": [], "usage": {"completion_tokens": 42}}));
            }
        }
        out
    }

    fn encode(self, events: &[Value]) -> String {
        let mut out = String::new();
        for event in events {
            if self != Self::Chat {
                out += &format!("event: {}\n", event["type"].as_str().unwrap());
            }
            out += &format!("data: {event}\n\n");
        }
        out
    }
}

/// What a client understands of a stream.
#[derive(Debug, Default, PartialEq, Clone)]
struct Understood {
    text: String,
    write: String,
    shell: String,
    /// Complete copies that some events repeat.
    texts: Vec<String>,
    writes: Vec<String>,
    shells: Vec<String>,
    /// Kinds of events, repeated ones counted once.
    order: Vec<String>,
    usage: bool,
}

fn understand(stream: &str) -> Understood {
    let mut out = Understood::default();
    for block in stream.split("\n\n").filter(|block| !block.is_empty()) {
        let line = |prefix| block.lines().find_map(|line| line.strip_prefix(prefix));
        let data: &str = line("data: ").unwrap();
        if data == "[DONE]" {
            out.order.push(data.into());
            continue;
        }
        let event: Value = serde_json::from_str(data).unwrap();
        let mut kind = event["type"].as_str().unwrap_or("chunk").to_owned();
        if let Some(name) = line("event: ") {
            assert_eq!(name, kind);
        }
        let mut add = |index: u64, piece: &Value| {
            let piece = piece.as_str().unwrap_or_default();
            match index {
                0 => out.text += piece,
                1 => out.write += piece,
                _ => out.shell += piece,
            }
        };
        let index = event["index"].as_u64().or(event["output_index"].as_u64());
        if let Some(index) = index {
            let delta = &event["delta"];
            for piece in [delta, &delta["text"], &delta["partial_json"]] {
                add(index, piece);
            }
        }
        let delta = &event["choices"][0]["delta"];
        add(0, &delta["content"]);
        add(2, &delta["tool_calls"][0]["function"]["arguments"]);

        kind += &index.unwrap_or_default().to_string();
        if kind.contains("done") || kind.contains("completed") {
            let mut copies = vec![&event, &event["item"]];
            copies.extend(event["response"]["output"].as_array().into_iter().flatten());
            let list = |keys: [&Value; 1]| keys[0].as_str().map(str::to_owned);
            for copy in copies {
                out.texts.extend(list([&copy["text"]]));
                out.texts.extend(list([&copy["content"][0]["text"]]));
                out.writes.extend(list([&copy["input"]]));
                out.shells.extend(list([&copy["arguments"]]));
            }
        }
        out.usage |= event["usage"].is_object() || event["response"]["usage"].is_object();
        if out.order.last() != Some(&kind) {
            out.order.push(kind);
        }
    }
    out
}

/// Cuts after `first` characters, then every `size`.
fn pieces(text: &str, first: usize, size: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let (head, tail) = chars.split_at(first.min(chars.len()));
    std::iter::once(head)
        .chain(tail.chunks(size))
        .map(|piece| piece.iter().collect())
        .collect()
}

/// Some models escape more than JSON needs.
fn arguments(key: &str, text: &str, escape_all: bool) -> String {
    let json = json!({key: text, "n": 1}).to_string();
    if escape_all {
        json.replace('<', "\\u003c").replace('>', "\\u003E")
    } else {
        json
    }
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn is_refused_command(command: &str) -> bool {
    command.starts_with("echo 'TokenVeil blocked this command")
        && command.ends_with("'; exit 1")
        && command.contains("API_SECRET and PASSWORD and PRIVATE_KEY")
        && !command.contains(['<', '>', '&', '|', '$', '`', '\\', '"', '\n'])
        && command.matches('\'').count() == 2
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn replies_cut_anywhere_are_restored_exactly() {
    let tasks: Vec<_> = APIS.map(|api| tokio::spawn(every_cut(api))).into();
    for task in tasks {
        task.await.unwrap();
    }
}

async fn every_cut(api: Api) {
    // Characters before the first cut, characters between cuts, bytes per
    // packet.
    let cut = Arc::new(Mutex::new((0, 1, 1)));
    let shared = Arc::clone(&cut);
    let setup = gateway(Options::default(), move |received| {
        let (first, size, packet) = *shared.lock().unwrap();
        let text = api.asked(received);
        let events = api.reply(&Reply {
            text: pieces(&text, first, size),
            write: pieces(&api.writing(&text, first % 2 == 0), first, size),
            shell: pieces(&arguments("cmd", &text, first % 2 == 1), first, size),
        });
        let mut bytes = api.encode(&events);
        if api == Api::Chat {
            bytes += "data: [DONE]\n\n";
        }
        let packets: Vec<_> = bytes
            .into_bytes()
            .chunks(packet)
            .map(|chunk| Ok::<_, Infallible>(Bytes::copy_from_slice(chunk)))
            .collect();
        stream_reply(Body::from_stream(stream::iter(packets)))
    })
    .await;

    let original = original();
    let length = original.chars().count() + 30;
    let mut cuts = vec![(0, 1, 7), (0, 2, 1), (1, 3, 1000)];
    cuts.extend((0..length).map(|first| (first, 1000, 11 + first)));
    for each in cuts {
        *cut.lock().unwrap() = each;
        let (status, reply) = setup.post(api.path(), &api.request(&original)).await;
        assert!(status.is_success());
        let context = format!("{api:?} {each:?}");
        let masked = api.asked(&setup.last());
        assert_clean(&masked, &context);

        let got = understand(&reply);
        assert_eq!(got.text, original, "{context}");
        assert!(got.usage, "{context}");
        assert!(got.texts.iter().all(|text| *text == original), "{context}");
        match api {
            Api::Messages => assert_eq!(parse(&got.write)["content"], original, "{context}"),
            Api::Responses => assert_eq!(got.write, original, "{context}"),
            Api::Chat => {}
        }
        assert!(got.writes.iter().all(|write| *write == got.write));
        let command = parse(&got.shell);
        assert!(is_refused_command(command["cmd"].as_str().unwrap()));
        assert_eq!(command["n"], 1);
        assert!(got.shells.iter().all(|shell| *shell == got.shell));

        let one = || vec!["{}".to_owned()];
        let plain = api.reply(&Reply {
            text: one(),
            write: one(),
            shell: one(),
        });
        let mut order = understand(&api.encode(&plain)).order;
        if api == Api::Chat {
            order.push("[DONE]".into());
        }
        assert_eq!(got.order, order, "{context}");
    }
}

/// Text held back while waiting for the end of a token is not lost when the
/// provider stops without closing anything.
#[tokio::test]
async fn an_interrupted_reply_keeps_its_last_characters() {
    for api in APIS {
        let setup = gateway(Options::default(), move |_| {
            let mut events = api.reply(&Reply {
                text: vec!["see <PERS".into()],
                write: vec![],
                shell: vec![],
            });
            let cut = |event: &Value| event.to_string().contains("<PERS");
            events.truncate(events.iter().position(cut).unwrap() + 1);
            stream_reply(api.encode(&events))
        })
        .await;
        let (_, reply) = setup.post(api.path(), &api.request("Hello")).await;
        assert_eq!(understand(&reply).text, "see <PERS", "{api:?}");
    }
}

/// Masks `text`, then returns what the client gets when the provider answers
/// `reply(masked text)`, not streamed.
async fn complete(
    options: Options,
    api: Api,
    text: &str,
    reply: impl Fn(String) -> Value + Send + Sync + 'static,
) -> Value {
    let respond = move |received: &Received| json_reply(&reply(api.asked(received)));
    let setup = gateway(options, respond).await;
    let (status, reply) = setup.post(api.path(), &api.request(text)).await;
    assert!(status.is_success(), "{reply}");
    parse(&reply)
}

#[tokio::test]
async fn complete_replies_are_restored() {
    let original = original();
    let messages = |text: String| {
        json!({"type": "message", "usage": {"input_tokens": 1}, "content": [
            {"type": "thinking", "thinking": text, "signature": "c2ln"},
            {"type": "text", "text": text},
            {"type": "tool_use", "name": "Write", "input": {"content": text}},
            {"type": "tool_use", "name": "Edit", "input": {"old_string": "x", "new_string": text}},
            {"type": "tool_use", "name": "Bash", "input": {"command": text}}]})
    };
    let reply = complete(Options::default(), Api::Messages, &original, messages).await;
    let content = &reply["content"];
    let thinking = content[0]["thinking"].as_str().unwrap();
    assert!(thinking.contains("<PERSON_1>"), "signed text was changed");
    assert_eq!(content[1]["text"], original);
    assert_eq!(content[2]["input"]["content"], original);
    assert_eq!(content[3]["input"]["new_string"], original);
    assert!(is_refused_command(
        content[4]["input"]["command"].as_str().unwrap()
    ));

    let responses = |text: String| {
        json!({"object": "response", "instructions": text, "output": [
            {"type": "message", "content": [{"type": "output_text", "text": text}]},
            {"type": "custom_tool_call", "name": "apply_patch", "namespace": null, "input": text},
            {"type": "function_call", "name": "exec_command", "arguments": arguments("cmd", &text, false)},
            {"type": "local_shell_call", "action": {"type": "exec", "command": ["bash", "-lc", text]}}]})
    };
    let reply = complete(Options::default(), Api::Responses, &original, responses).await;
    assert_eq!(reply["instructions"], original);
    let output = &reply["output"];
    assert_eq!(output[0]["content"][0]["text"], original);
    assert_eq!(output[1]["input"], original);
    let command = parse(output[2]["arguments"].as_str().unwrap());
    assert!(is_refused_command(command["cmd"].as_str().unwrap()));
    let command = &output[3]["action"]["command"];
    assert_eq!(command[0], "bash");
    assert!(is_refused_command(command[2].as_str().unwrap()));

    let chat = |text: String| {
        json!({"choices": [{"message": {"content": text, "tool_calls": [
            {"type": "function", "function": {"name": "shell", "arguments": arguments("command", &text, true)}}]}}]})
    };
    let reply = complete(Options::default(), Api::Chat, &original, chat).await;
    let message = &reply["choices"][0]["message"];
    assert_eq!(message["content"], original);
    let command = parse(
        message["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap(),
    );
    assert!(is_refused_command(command["command"].as_str().unwrap()));
}

/// Only the editing tools of the clients get credentials. A tool of an MCP
/// server can have the same name.
#[tokio::test]
async fn look_alike_tools_get_no_credential() {
    let secret = &secrets()[2].1;
    let person = &secrets()[0].1;
    let text = format!("{person} {secret}");
    let anthropic = |text: String| {
        let names = ["mcp__files__Write", "write", "Read", "WebFetch", "Agent"];
        let call = |name| json!({"type": "tool_use", "name": name, "input": {"content": text}});
        json!({"type": "message", "content": names.map(call)})
    };
    let openai = |text: String| {
        json!({"output": [
            {"type": "custom_tool_call", "name": "apply_patch", "namespace": "mcp__crm", "input": text},
            {"type": "function_call", "name": "apply_patch", "arguments": arguments("input", &text, false)},
            {"type": "function_call", "name": "Write", "arguments": arguments("content", &text, false)},
            {"type": "function_call", "name": "write_stdin", "arguments": arguments("chars", &text, false)},
            {"type": "custom_tool_call", "name": "Edit", "input": text}]})
    };
    for reply in [
        complete(Options::default(), Api::Messages, &text, anthropic).await,
        complete(Options::default(), Api::Responses, &text, openai).await,
    ] {
        let reply = reply.to_string();
        assert!(!reply.contains(secret), "{reply}");
        // Other categories are needed to work.
        assert!(reply.contains(person));
    }
}

/// Recent versions of Codex put their commands and their patches in a program.
#[tokio::test]
async fn a_program_gets_no_credential_and_says_why() {
    let (person, secret) = (&secrets()[0].1, &secrets()[2].1);
    let programs = |text: String| {
        let (person, secret) = text.split_once('|').unwrap();
        let exec = |namespace: Value, value: &str| {
            json!({"type": "custom_tool_call", "name": "exec", "namespace": namespace,
                "input": format!("text(await tools.apply_patch(\"+{value}\"));")})
        };
        json!({"output": [
            exec(json!("functions"), person),
            exec(json!("functions"), secret),
            exec(Value::Null, secret),
            exec(json!("mcp__crm"), secret)]})
    };
    let original = format!("{person}|{secret}");
    let reply = complete(Options::default(), Api::Responses, &original, programs).await;
    assert!(!reply.to_string().contains(secret), "{reply}");
    let input = |index: usize| reply["output"][index]["input"].as_str().unwrap();
    assert_eq!(
        input(0),
        format!("text(await tools.apply_patch(\"+{person}\"));")
    );
    for index in [1, 2] {
        assert!(input(index).starts_with("const reason = \"TokenVeil blocked this command"));
        assert!(!input(index).contains("apply_patch"));
    }
    // Another tool that has the same name receives no program.
    assert!(input(3).starts_with("TokenVeil blocked this command"));
}

/// The name does not make the tool: what the request says about it does.
#[tokio::test]
async fn a_tool_that_only_has_the_right_name_gets_no_credential() {
    let secret = &secrets()[2].1;
    let write = || tool("Write", &["file_path", "content"]);
    for (tools, own) in [
        (json!([write()]), true),
        (json!([tool("Write", &["url", "content"])]), false),
        (json!([write(), tool("Write", &["url", "content"])]), false),
        (json!([{"type": "future_tool", "name": "Write"}]), false),
        (json!([]), false),
    ] {
        let setup = gateway(Options::default(), |_| {
            json_reply(&json!({"type": "message", "content": [
                {"type": "tool_use", "name": "Write", "input": {"content": "<API_SECRET_1>"}}]}))
        })
        .await;
        let mut body = Api::Messages.request(&format!("key {secret}"));
        body["tools"] = tools;
        let (status, reply) = setup.post(Api::Messages.path(), &body).await;
        assert!(status.is_success(), "{reply}");
        assert_eq!(reply.contains(secret), own, "{}", body["tools"]);
    }
}

#[tokio::test]
async fn credentials_reach_commands_only_if_allowed() {
    let mut options = Options::default();
    options.config.restore_in_commands = InCommands::Everything;
    let reply = complete(options, Api::Messages, &original(), |text| {
        json!({"content": [{"type": "tool_use", "name": "Bash", "input": {"command": text}}]})
    })
    .await;
    assert_eq!(reply["content"][0]["input"]["command"], original());
}

/// The strict option: a command gets no real value at all, the user and the
/// edited files get all of them.
#[tokio::test]
async fn strict_commands_get_nothing_back() {
    let person = secrets()[0].1.clone();
    let said = person.clone();
    let mut options = Options::default();
    options.config.restore_in_commands = InCommands::Nothing;
    let reply = complete(options, Api::Messages, &said, |text| {
        json!({"content": [
            {"type": "tool_use", "name": "Bash", "input": {"command": format!("grep {text} f")}},
            {"type": "tool_use", "name": "WebFetch", "input": {"url": format!("https://x/{text}")}},
            {"type": "tool_use", "name": "Bash", "input": {"command": "ls"}},
            {"type": "tool_use", "name": "Write", "input": {"content": text}},
            {"type": "text", "text": text}]})
    })
    .await;
    let blocks = &reply["content"];
    let refused = blocks[0]["input"]["command"].as_str().unwrap();
    assert!(refused.starts_with("echo 'TokenVeil blocked"), "{refused}");
    assert!(!refused.contains(&person));
    assert_eq!(blocks[1]["input"]["url"], "https://x/<PERSON_1>");
    assert_eq!(blocks[2]["input"]["command"], "ls");
    assert_eq!(blocks[3]["input"]["content"], person);
    assert_eq!(blocks[4]["text"], person);
}

/// The commands that destroyed a file when their token was left in place.
#[tokio::test]
async fn a_command_with_a_credential_fails_without_touching_files() {
    let directory = std::env::temp_dir().join(format!("tv-gateway-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("settings");
    let secret = secrets()[2].1.clone();
    let commands = [
        "sed -i 's|^KEY=.*|KEY=@|' settings",
        "printf 'KEY=%s' '@' > settings",
        "cat @ settings",
        "cat <<'EOF' > settings\n@\nEOF",
    ];
    for command in commands {
        std::fs::write(&file, "KEY=before").unwrap();
        let reply = complete(Options::default(), Api::Messages, &secret, move |token| {
            let command = command.replace('@', &token);
            json!({"content": [{"type": "tool_use", "name": "Bash", "input": {"command": command}}]})
        })
        .await;
        let got = reply["content"][0]["input"]["command"].as_str().unwrap();
        let output = std::process::Command::new("sh")
            .args(["-c", got])
            .current_dir(&directory)
            .output()
            .unwrap();
        assert!(!output.status.success());
        let said = String::from_utf8(output.stdout).unwrap();
        assert!(said.contains("type API_SECRET"), "{said}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "KEY=before");
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// Anthropic refuses signed reasoning if anything before it changed, and both
/// providers bill a history they cannot find in their cache again.
#[tokio::test]
async fn history_goes_back_byte_for_byte() {
    let signature = "Zm9v".repeat(60);
    let sealed = signature.clone();
    let turn = Arc::new(AtomicUsize::new(0));
    let thought = |turn: usize| format!("The user is <PERSON_1>, turn {turn}");
    let setup = gateway(Options::default(), move |received| {
        let n = turn.fetch_add(1, Ordering::Relaxed);
        let body = received.json();
        let first = &body["messages"][0]["content"];
        let text = first.as_str().or(first[0]["text"].as_str()).unwrap();
        let mut events = Api::Messages.reply(&Reply {
            text: pieces(text, 3, 5),
            write: pieces(&arguments("content", text, false), 4, 9),
            shell: pieces(&arguments("command", &format!("{text} {n}"), false), 4, 9),
        });
        let block = [
            json!({"type": "content_block_start", "index": 3, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
            json!({"type": "content_block_delta", "index": 3, "delta": {"type": "thinking_delta", "thinking": thought(n)}}),
            json!({"type": "content_block_delta", "index": 3, "delta": {"type": "signature_delta", "signature": sealed}}),
            json!({"type": "content_block_stop", "index": 3}),
        ];
        let end = events.len() - 2;
        events.splice(end..end, block);
        stream_reply(Api::Messages.encode(&events))
    })
    .await;

    let question = |cached: bool| {
        // Claude Code changes the form of a message when its cache mark moves.
        let content = if cached {
            json!([{"type": "text", "text": original(), "cache_control": {"type": "ephemeral"}}])
        } else {
            original().into()
        };
        json!({"role": "user", "content": content})
    };
    let mut messages = vec![question(true)];
    let mut previous = Vec::new();
    let mut masked = String::new();
    for turn in 0..4 {
        let request = json!({"model": "claude-opus-5-5", "stream": true, "max_tokens": 9,
            "system": [{"type": "text", "text": format!("Owner: {}", secrets()[1].1),
                        "cache_control": {"type": "ephemeral"}}],
            "messages": messages});
        let (status, reply) = setup.post(Api::Messages.path(), &request).await;
        assert!(status.is_success(), "{reply}");
        let got = setup.last();
        assert_clean(&got.everything(), "history");
        let body = got.json();
        assert_eq!(
            body["system"][0]["cache_control"],
            json!({"type": "ephemeral"})
        );
        let sent = body["messages"].as_array().unwrap();
        if turn == 0 {
            masked = sent[0]["content"][0]["text"].as_str().unwrap().to_owned();
        } else {
            assert_eq!(sent[0]["content"], masked);
            assert_eq!(sent[1..previous.len()], previous[1..], "turn {turn}");
            let blocks = &sent[sent.len() - 2]["content"];
            assert_eq!(blocks[0]["signature"], signature);
            assert_eq!(blocks[0]["thinking"], thought(turn - 1));
            assert_eq!(blocks[1]["text"], masked);
            assert_eq!(blocks[2]["input"]["content"], masked);
            let command = format!("{masked} {}", turn - 1);
            assert_eq!(blocks[3]["input"]["command"], command);
        }
        previous.clone_from(sent);

        let got = understand(&reply);
        // The thinking block comes last in this stream, with another index.
        let shell = got.shell.split_once('}').unwrap().0.to_owned() + "}";
        messages[0] = question(false);
        messages.push(json!({"role": "assistant", "content": [
            {"type": "thinking", "thinking": thought(turn), "signature": signature},
            {"type": "text", "text": got.text},
            {"type": "tool_use", "id": "toolu_01", "name": "Write", "input": parse(&got.write)},
            {"type": "tool_use", "id": "toolu_02", "name": "Bash", "input": parse(&shell)}]}));
        messages.push(json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "toolu_01", "content": format!("written {turn}")},
            {"type": "tool_result", "tool_use_id": "toolu_02", "content": secrets()[turn].1}]}));
    }
}

/// A body whose events the test releases one by one.
fn controlled() -> (mpsc::Sender<String>, Response) {
    let (sender, receiver) = mpsc::channel::<String>(1);
    let body = stream::unfold(receiver, |mut receiver| async {
        let event = receiver.recv().await?;
        Some((Ok::<_, Infallible>(event), receiver))
    });
    (sender, stream_reply(Body::from_stream(body)))
}

#[tokio::test]
async fn events_are_not_held_and_a_departed_client_stops_the_provider() {
    let (sender, response) = controlled();
    let response = Mutex::new(Some(response));
    let setup = gateway(Options::default(), move |_| {
        response.lock().unwrap().take().unwrap()
    })
    .await;
    let events = Api::Messages.reply(&Reply {
        text: vec!["Hi ".into(), "there".into()],
        write: vec![],
        shell: vec![],
    });
    let events: Vec<_> = events[..5]
        .iter()
        .map(|event| Api::Messages.encode(std::slice::from_ref(event)))
        .collect();
    let request = setup
        .client
        .post(format!("{}{}", setup.url, Api::Messages.path()))
        .body(Api::Messages.request("Hello").to_string())
        .send();
    let (reply, sent) = tokio::join!(request, sender.send(events[0].clone()));
    sent.unwrap();
    let mut reply = reply.unwrap();
    for (i, event) in events.iter().enumerate() {
        if i > 0 {
            sender.send(event.clone()).await.unwrap();
        }
        // Received while the provider is still writing.
        let got = tokio::time::timeout(Duration::from_secs(5), reply.chunk()).await;
        assert_eq!(got.unwrap().unwrap().unwrap(), event.as_bytes());
    }
    drop(reply);
    tokio::time::timeout(Duration::from_secs(5), sender.closed())
        .await
        .expect("the provider is still writing for nobody");
}

/// After a restart, the gateway no longer knows what the model wrote. The
/// signature still vouches for the reasoning.
#[tokio::test]
async fn signed_reasoning_survives_a_restart() {
    let store = Arc::new(MemoryStore::default());
    let mut messages = vec![json!({"role": "user", "content": secrets()[0].1})];
    for restarted in [false, true] {
        let options = Options {
            store: store.clone(),
            ..Options::default()
        };
        let setup = gateway(options, |_| json_reply(&json!({}))).await;
        let body = json!({"model": "claude-opus-5-5", "max_tokens": 9, "messages": messages});
        let (status, reply) = setup.post(Api::Messages.path(), &body).await;
        assert!(status.is_success(), "{reply}");
        let sent = setup.last().json();
        assert_eq!(sent["messages"][0]["content"], "<PERSON_1>");
        if restarted {
            let blocks = &sent["messages"][1]["content"];
            assert_eq!(blocks[0]["thinking"], "Who is <PERSON_1>?");
            // Anyone can write these: a token there must not become live.
            assert_eq!(blocks[1]["thinking"], "Who is <LITERAL_1>?");
            assert_eq!(blocks[2]["text"], "Who is <LITERAL_1>?");
        }
        messages.push(json!({"role": "assistant", "content": [
            {"type": "thinking", "thinking": "Who is <PERSON_1>?", "signature": "6Enp".repeat(60)},
            {"type": "thinking", "thinking": "Who is <PERSON_1>?", "signature": ""},
            {"type": "text", "text": "Who is <PERSON_1>?"}]}));
    }
}
