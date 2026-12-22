//! Directory server on a local port: simple bind, search, StartTLS.

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use bytes::BytesMut;
use lber::common::TagClass;
use lber::parse::parse_tag;
use lber::structure::{StructureTag, PL};
use lber::write::encode_into;
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::{self, ServerConfig};
use tokio_rustls::TlsAcceptor;

pub const SERVICE: &str = "cn=reader,dc=example";
pub const SERVICE_PASSWORD: &str = "reader-fictitious";
pub const USER_PASSWORD: &str = "directory-fictitious";

/// One entry: its name, then its attributes.
type Entry = (String, Vec<(String, String)>);

/// The directory at the start.
const ENTRIES: &[(&str, &[(&str, &str)])] = &[
    (
        "uid=carla,ou=people,dc=example",
        &[
            ("uid", "carla"),
            ("memberOf", "cn=sales,ou=groups,dc=example"),
        ],
    ),
    ("uid=denis,ou=people,dc=example", &[("uid", "denis")]),
    // The same name twice.
    ("uid=twin,ou=people,dc=example", &[("uid", "twin")]),
    ("uid=twin,ou=old,dc=example", &[("uid", "twin")]),
    (
        "cn=sales,ou=groups,dc=example",
        &[
            ("cn", "sales"),
            ("member", "uid=carla,ou=people,dc=example"),
        ],
    ),
    (
        "cn=staff,ou=groups,dc=example",
        &[
            ("cn", "staff"),
            ("memberUid", "carla"),
            ("memberUid", "twin"),
        ],
    ),
    (
        "cn=away,dc=elsewhere",
        &[("member", "uid=carla,ou=people,dc=example")],
    ),
];

struct Authority {
    issuer: Issuer<'static, KeyPair>,
    _file: tempfile::NamedTempFile,
}

/// Certificate authority trusted by this process, as an administrator would
/// add it to the system.
fn authority() -> &'static Authority {
    static AUTHORITY: OnceLock<Authority> = OnceLock::new();
    AUTHORITY.get_or_init(|| {
        let (issuer, pem) = new_authority();
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), pem).unwrap();
        std::env::set_var("SSL_CERT_FILE", file.path());
        Authority {
            issuer,
            _file: file,
        }
    })
}

fn new_authority() -> (Issuer<'static, KeyPair>, String) {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let pem = params.self_signed(&key).unwrap().pem();
    (Issuer::new(params, key), pem)
}

#[derive(Clone)]
pub struct Directory {
    pub port: u16,
    mode: Mode,
    entries: Arc<Mutex<Vec<Entry>>>,
    /// Closes every connection at once.
    silent: Arc<AtomicBool>,
    /// Every name that tried to sign in, and whether the link was encrypted.
    pub binds: Arc<Mutex<Vec<(String, bool)>>>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// `ldaps://`
    Tls,
    /// `ldap://`, with StartTLS on request.
    Plain,
    /// `ldaps://` with a certificate of an unknown authority.
    Untrusted,
    /// `ldap://`, refusing StartTLS.
    NoStartTls,
}

impl Directory {
    pub async fn start(mode: Mode) -> Self {
        let trusted = authority();
        let key = KeyPair::generate().unwrap();
        let params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
        let certificate = if mode == Mode::Untrusted {
            params.signed_by(&key, &new_authority().0).unwrap()
        } else {
            params.signed_by(&key, &trusted.issuer).unwrap()
        };
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![certificate.der().clone()],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
            )
            .unwrap();
        let tls = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let directory = Self {
            port: listener.local_addr().unwrap().port(),
            mode,
            entries: Arc::new(Mutex::new(ENTRIES.iter().map(owned).collect())),
            silent: Arc::default(),
            binds: Arc::default(),
        };
        let shared = directory.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (tls, shared) = (tls.clone(), shared.clone());
                if shared.silent.load(Ordering::SeqCst) {
                    continue;
                }
                tokio::spawn(async move {
                    // True: the client asked for StartTLS.
                    if !matches!(mode, Mode::Plain | Mode::NoStartTls)
                        || shared.talk(&mut socket, false).await
                    {
                        if let Ok(mut socket) = tls.accept(socket).await {
                            shared.talk(&mut socket, true).await;
                        }
                    }
                });
            }
        });
        directory
    }

    pub fn fall_silent(&self, silent: bool) {
        self.silent.store(silent, Ordering::SeqCst);
    }

    pub fn add(&self, dn: &str, attributes: &[(&str, &str)]) {
        self.entries.lock().unwrap().push(owned(&(dn, attributes)));
    }

    /// Changes the attributes of an entry.
    pub fn change(&self, dn: &str, change: impl FnOnce(&mut Vec<(String, String)>)) {
        let mut entries = self.entries.lock().unwrap();
        let entry = entries.iter_mut().find(|(name, _)| name == dn).unwrap();
        change(&mut entry.1);
    }

    pub fn set(&self, dn: &str, name: &str, value: &str) {
        self.change(dn, |attributes| {
            attributes.push((name.into(), value.into()))
        });
    }

    pub fn remove(&self, dn: &str) {
        self.entries.lock().unwrap().retain(|(name, _)| name != dn);
    }

    pub fn names(&self) -> Vec<String> {
        let binds = self.binds.lock().unwrap();
        binds.iter().map(|(name, _)| name.clone()).collect()
    }

    async fn talk<S: AsyncRead + AsyncWrite + Unpin>(&self, socket: &mut S, secure: bool) -> bool {
        let mut buffer = Vec::new();
        loop {
            let parsed = parse_tag(&buffer)
                .ok()
                .map(|(rest, tag)| (buffer.len() - rest.len(), tag));
            let Some((length, message)) = parsed else {
                match socket.read_buf(&mut buffer).await {
                    Ok(0) | Err(_) => return false,
                    Ok(_) => continue,
                }
            };
            buffer.drain(..length);
            let mut parts = message.expect_constructed().unwrap().into_iter();
            let id = parts.next().unwrap();
            let request = parts.next().unwrap();
            let upgrade = request.id == 23;
            for answer in self.answers(request, secure) {
                let message = sequence(TagClass::Universal, 16, vec![id.clone(), answer]);
                let mut bytes = BytesMut::new();
                encode_into(&mut bytes, message).unwrap();
                if socket.write_all(&bytes).await.is_err() {
                    return false;
                }
            }
            if upgrade && self.mode == Mode::Plain {
                return true;
            }
        }
    }

    fn answers(&self, request: StructureTag, secure: bool) -> Vec<StructureTag> {
        match request.id {
            0 => {
                let fields = request.expect_constructed().unwrap();
                let (name, password) = (text(&fields[1]), text(&fields[2]));
                self.binds.lock().unwrap().push((name.clone(), secure));
                let entries = self.entries.lock().unwrap();
                let known = entries.iter().any(|(dn, _)| *dn == name);
                let right = password.is_empty()
                    || (name == SERVICE && password == SERVICE_PASSWORD)
                    || (known && password == USER_PASSWORD);
                vec![result(1, if right { 0 } else { 49 })]
            }
            3 => {
                let fields = request.expect_constructed().unwrap();
                let base = text(&fields[0]);
                let whole = matches!(&fields[1].payload, PL::P(scope) if scope == &[2]);
                let entries = self.entries.lock().unwrap();
                let mut answers: Vec<StructureTag> = entries
                    .iter()
                    .filter(|(dn, _)| *dn == base || (whole && dn.ends_with(&base)))
                    .filter(|entry| matches_filter(&fields[6], entry))
                    .map(entry)
                    .collect();
                answers.push(result(5, 0));
                answers
            }
            23 => vec![result(24, u8::from(self.mode != Mode::Plain))],
            _ => Vec::new(),
        }
    }
}

fn matches_filter(filter: &StructureTag, entry: &Entry) -> bool {
    match (&filter.payload, filter.id) {
        (PL::C(parts), 0) => parts.iter().all(|part| matches_filter(part, entry)),
        (PL::C(parts), 1) => parts.iter().any(|part| matches_filter(part, entry)),
        (PL::C(parts), 3) => {
            let (name, value) = (text(&parts[0]), text(&parts[1]));
            entry.1.iter().any(|(n, v)| *n == name && *v == value)
        }
        (PL::P(_), 7) => {
            let name = text(filter);
            name == "objectClass" || entry.1.iter().any(|(n, _)| *n == name)
        }
        _ => false,
    }
}

fn owned((dn, attributes): &(&str, &[(&str, &str)])) -> Entry {
    let text = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
    ((*dn).to_owned(), attributes.iter().map(text).collect())
}

fn text(tag: &StructureTag) -> String {
    match &tag.payload {
        PL::P(bytes) => String::from_utf8(bytes.clone()).unwrap(),
        PL::C(_) => panic!("a text was expected"),
    }
}

fn sequence(class: TagClass, id: u64, parts: Vec<StructureTag>) -> StructureTag {
    StructureTag {
        class,
        id,
        payload: PL::C(parts),
    }
}

fn bytes(id: u64, value: &[u8]) -> StructureTag {
    StructureTag {
        class: TagClass::Universal,
        id,
        payload: PL::P(value.to_vec()),
    }
}

fn result(id: u64, code: u8) -> StructureTag {
    let parts = vec![
        bytes(10, &[code]),
        bytes(4, b""),
        bytes(4, b"secret detail"),
    ];
    sequence(TagClass::Application, id, parts)
}

fn entry((dn, attributes): &Entry) -> StructureTag {
    let attributes = attributes
        .iter()
        .map(|(name, value)| {
            let values = sequence(TagClass::Universal, 17, vec![bytes(4, value.as_bytes())]);
            sequence(
                TagClass::Universal,
                16,
                vec![bytes(4, name.as_bytes()), values],
            )
        })
        .collect();
    let attributes = sequence(TagClass::Universal, 16, attributes);
    sequence(
        TagClass::Application,
        4,
        vec![bytes(4, dn.as_bytes()), attributes],
    )
}
