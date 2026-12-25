//! A JMAP client (RFC 8620, the core; RFC 8621, mail): what the sync (`sync.rs`) says to the
//! server. Blocking, over ureq with macOS's TLS, on the sync's own threads (never gpui's).
//!
//! It finds the server's session from the address it's given (`/.well-known/jmap`, followed to
//! the session on the same host), signs every request with a Bearer token (a Fastmail API token,
//! a Stalwart API key), and resolves the session's URLs against where the session came from (a
//! server may give them relative). The methods are JSON (`call`), their answers read into the
//! types below (`Responses::get`); a method's error is a `MethodError`, its `type` kept.

use std::collections::HashMap;
use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, FixedOffset, Utc};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub const CORE: &str = "urn:ietf:params:jmap:core";
pub const MAIL: &str = "urn:ietf:params:jmap:mail";
pub const SUBMISSION: &str = "urn:ietf:params:jmap:submission";
/// Contacts (RFC 9610): the address book's cards (`sync/cards.rs`).
pub const CONTACTS: &str = "urn:ietf:params:jmap:contacts";

/// What every request says it uses, whatever the session offers: the core and mail. Sending
/// (`SUBMISSION`) is said only when the session offers it (`Session::using`): a server refuses a
/// whole request that names one it doesn't (`unknownCapability`, RFC 8620 §3.6.1).
const ALWAYS: [&str; 2] = [CORE, MAIL];

/// How long a request may take before it's given up (and tried again later: the sync goes
/// offline). A download or an upload may take longer, as long as its bytes keep coming.
const TIMEOUT: Duration = Duration::from_secs(60);
/// The most a download may be: a message's attachments together, at most, on Fastmail.
const LARGEST_DOWNLOAD: u64 = 100 * 1024 * 1024;
/// The most a request's answer may be: a batch of messages (`sync::BATCH`), their text and HTML
/// whole. Past ureq's own 10 MB, which one batch of large newsletters can reach.
const LARGEST_ANSWER: u64 = 256 * 1024 * 1024;
/// How many redirects finding the session follows.
const REDIRECTS: usize = 5;

/// The token was refused (401, 403): signing in again is what helps, not trying again.
#[derive(Debug)]
pub struct Unauthorized;

impl fmt::Display for Unauthorized {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the server refused the token")
    }
}

impl std::error::Error for Unauthorized {}

/// The session has no account for mail: the token wasn't given access to it (on Fastmail, a
/// token made without Email).
#[derive(Debug)]
pub struct NoMail;

impl fmt::Display for NoMail {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the token can't read mail")
    }
}

impl std::error::Error for NoMail {}

/// The server answered with a status that isn't success (nor 401 or 403: `Unauthorized`), and
/// the start of what it said.
#[derive(Debug)]
pub struct HttpStatus {
    pub status: u16,
    pub body: String,
}

impl fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "the server answered {}: {}", self.status, self.body)
    }
}

impl std::error::Error for HttpStatus {}

/// An answer longer than what's read of one, in bytes: asked for less, the server may fit it.
#[derive(Debug)]
pub struct TooLarge(pub u64);

impl fmt::Display for TooLarge {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "the server's answer is longer than {} bytes", self.0)
    }
}

impl std::error::Error for TooLarge {}

/// Whether `error` is the connection's or the server's, whatever it was asked: not reached, the
/// token refused, or it's busy or down for now. Any other is of what was asked alone, and what
/// else there is to ask may go well.
pub fn unreachable(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        if let Some(error) = cause.downcast_ref::<ureq::Error>() {
            // Of the request itself: a header or an address that can't be sent.
            return !matches!(error, ureq::Error::Http(_) | ureq::Error::BadUri(_));
        }
        cause.is::<Unauthorized>()
            || cause.is::<std::io::Error>()
            || (cause.downcast_ref::<HttpStatus>())
                .is_some_and(|answer| matches!(answer.status, 429 | 502 | 503 | 504))
    })
}

/// A method's error (`["error", {"type": …}, id]`): `kind` is its type, as RFC 8620 §3.6.2 and
/// RFC 8621 name them (`notFound`, `cannotCalculateChanges`, `stateMismatch`, …).
#[derive(Clone, Debug, Deserialize)]
pub struct MethodError {
    #[serde(rename = "type")]
    pub kind: String,
    pub description: Option<String>,
}

impl fmt::Display for MethodError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.description {
            Some(description) => write!(f, "{}: {description}", self.kind),
            None => f.write_str(&self.kind),
        }
    }
}

impl std::error::Error for MethodError {}

/// Whether `error` is a method's, of the type `kind`.
pub fn is_method_error(error: &anyhow::Error, kind: &str) -> bool {
    (error.downcast_ref::<MethodError>()).is_some_and(|error| error.kind == kind)
}

/// What `Foo/set` says it couldn't do to one object (`notCreated`, `notUpdated`,
/// `notDestroyed`): a `SetError`.
#[derive(Clone, Debug, Deserialize)]
pub struct SetError {
    #[serde(rename = "type")]
    pub kind: String,
    pub description: Option<String>,
    /// `blobNotFound`'s: the blobs it doesn't have (RFC 8621 §4.6).
    #[serde(default, rename = "notFound")]
    pub not_found: Vec<String>,
}

impl fmt::Display for SetError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.description {
            Some(description) => write!(f, "{}: {description}", self.kind),
            None => f.write_str(&self.kind),
        }
    }
}

/// The session (RFC 8620 §2), its URLs resolved against where it came from.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    #[serde(default)]
    pub capabilities: HashMap<String, Value>,
    #[serde(default)]
    pub primary_accounts: HashMap<String, String>,
    /// The accounts the token may use, by their ids (RFC 8620 §2).
    #[serde(default)]
    pub accounts: HashMap<String, SessionAccount>,
    pub username: String,
    pub api_url: String,
    pub download_url: String,
    pub upload_url: String,
    #[serde(default)]
    pub event_source_url: String,
}

/// One of the session's accounts: whether the token may change it, and what it may do there.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionAccount {
    #[serde(default)]
    pub is_read_only: bool,
    #[serde(default)]
    pub account_capabilities: HashMap<String, Value>,
}

/// What a token may do with its account, from its session: what Settings says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    /// Who the session says it is.
    pub username: String,
    /// It may send mail (`urn:ietf:params:jmap:submission`).
    pub can_send: bool,
    /// Nothing may be changed on the server (`isReadOnly`): moves, drafts and sending stay here.
    pub read_only: bool,
    /// It may read and write the address book (`urn:ietf:params:jmap:contacts`).
    pub can_contacts: bool,
}

impl Session {
    /// The account mail is in: the session's primary one for mail, or `NoMail`.
    pub fn mail_account(&self) -> Result<String> {
        Ok(self.primary_accounts.get(MAIL).cloned().ok_or(NoMail)?)
    }

    /// What a request says it uses: the core and mail, and sending and contacts if the session
    /// offers them.
    pub fn using(&self) -> Vec<&'static str> {
        let mut using = ALWAYS.to_vec();
        for capability in [SUBMISSION, CONTACTS] {
            if self.capabilities.contains_key(capability) {
                using.push(capability);
            }
        }
        using
    }

    /// The account the address book is in, if the token may reach it: the session's primary one
    /// for contacts, that lists contacts among what it can do (or lists nothing).
    pub fn contacts_account(&self) -> Option<String> {
        if !self.capabilities.contains_key(CONTACTS) {
            return None;
        }
        let account = self.primary_accounts.get(CONTACTS)?;
        self.accounts
            .get(account)
            .is_none_or(|listed| {
                listed.account_capabilities.is_empty()
                    || listed.account_capabilities.contains_key(CONTACTS)
            })
            .then(|| account.clone())
    }

    /// Whether `account` can send: the session offers it, and the account (if it lists what it
    /// can do) has it.
    pub fn can_submit(&self, account: &str) -> bool {
        self.capabilities.contains_key(SUBMISSION)
            && self.accounts.get(account).is_none_or(|account| {
                account.account_capabilities.is_empty()
                    || account.account_capabilities.contains_key(SUBMISSION)
            })
    }

    /// Whether `account` can't be changed (`isReadOnly`).
    pub fn read_only(&self, account: &str) -> bool {
        self.accounts
            .get(account)
            .is_some_and(|account| account.is_read_only)
    }

    /// What the token may do with `account`.
    pub fn access(&self, account: &str) -> Access {
        Access {
            username: self.username.clone(),
            can_send: self.can_submit(account),
            read_only: self.read_only(account),
            can_contacts: self.contacts_account().is_some(),
        }
    }

    /// The most one upload may be, in bytes (`maxSizeUpload`, RFC 8620 §2), if it says.
    pub fn max_size_upload(&self) -> Option<u64> {
        (self.capabilities.get(CORE))
            .and_then(|core| core.get("maxSizeUpload"))
            .and_then(Value::as_u64)
    }

    /// The most a message's attachments may be together, unencoded, in bytes, in `account`
    /// (`maxSizeAttachmentsPerEmail`, RFC 8621 §1.3.1), if it says.
    pub fn max_size_attachments(&self, account: &str) -> Option<u64> {
        (self.accounts.get(account))
            .and_then(|account| account.account_capabilities.get(MAIL))
            .and_then(|mail| mail.get("maxSizeAttachmentsPerEmail"))
            .and_then(Value::as_u64)
    }

    /// The core capability's limit, `name`, or `default` if it doesn't say.
    fn core_limit(&self, name: &str, default: usize) -> usize {
        (self.capabilities.get(CORE))
            .and_then(|core| core.get(name))
            .and_then(Value::as_u64)
            .map_or(default, |limit| limit as usize)
            .max(1)
    }
}

pub struct Client {
    agent: ureq::Agent,
    /// For the push stream, downloads and uploads: a timeout for each read and write, none for the
    /// whole. The stream goes on for as long as the app runs, and a large file takes what it takes.
    stream: ureq::Agent,
    authorization: String,
    pub session: Session,
    /// The account mail is in (the session's primary one for mail).
    pub account: String,
    /// The most that's read of an answer (`LARGEST_ANSWER`, or less in a test).
    largest_answer: u64,
}

/// Which of a template's variables (`{accountId}`) take which values: in a download's or the push
/// stream's URL.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut url = template.to_string();
    for (name, value) in values {
        url = url.replace(&format!("{{{name}}}"), &percent_encode(value));
    }
    url
}

/// `value` as a URL's path segment or query value: everything but letters, digits and `-._~`
/// percent-encoded.
fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `url` resolved against `base`: as it is if it's absolute, from `base`'s origin if it starts
/// with `/`, from `base`'s folder otherwise.
pub fn resolve(base: &str, url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        return url.to_string();
    }
    let origin_end = base
        .find("://")
        .and_then(|scheme| base[scheme + 3..].find('/').map(|path| scheme + 3 + path))
        .unwrap_or(base.len());
    if url.starts_with('/') {
        format!("{}{url}", &base[..origin_end])
    } else {
        let folder = match base[origin_end..].rfind('/') {
            Some(slash) => &base[..origin_end + slash + 1],
            None => &base[..origin_end],
        };
        let separator = if folder.ends_with('/') { "" } else { "/" };
        format!("{folder}{separator}{url}")
    }
}

/// A URL's scheme and host (and port), to tell whether a redirect stays on the same server.
fn origin(url: &str) -> &str {
    let Some(scheme) = url.find("://") else {
        return url;
    };
    match url[scheme + 3..].find('/') {
        Some(path) => &url[..scheme + 3 + path],
        None => url,
    }
}

/// Check the authority before attaching credentials. The local test server uses HTTP.
/// A session can delegate to another HTTPS host, but never downgrade its connection.
pub fn validate_server(server: &str) -> Result<()> {
    anyhow::ensure!(
        server.starts_with("https://") || server.starts_with("http://"),
        "invalid JMAP URL scheme"
    );
    let uri: ureq::http::Uri = server.parse().context("invalid JMAP server URL")?;
    let authority = uri.authority().context("missing JMAP server host")?;
    anyhow::ensure!(
        !authority.as_str().contains(['@', '{', '}']) && !authority.host().is_empty(),
        "invalid JMAP server host"
    );
    anyhow::ensure!(
        uri.scheme_str() == Some("https")
            || (uri.scheme_str() == Some("http")
                && matches!(authority.host(), "127.0.0.1" | "[::1]" | "localhost")),
        "JMAP requires HTTPS except on loopback"
    );
    Ok(())
}

fn session_endpoint(base: &str, endpoint: &str) -> Result<String> {
    let url = resolve(base, endpoint);
    validate_server(&url)?;
    anyhow::ensure!(
        url.starts_with("https://") || origin(&url) == origin(base),
        "refusing an insecure JMAP endpoint"
    );
    Ok(url)
}

fn agent(server: &str, timeout: Option<Duration>) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let mut config = ureq::Agent::config_builder();
    // Never pass a loopback test token through an environment-configured HTTP proxy.
    if server.starts_with("http://") {
        config = config.proxy(None);
    }
    config
        .tls_config(tls)
        .timeout_global(timeout)
        .timeout_per_read(Some(Duration::from_secs(90)))
        .timeout_per_write(Some(TIMEOUT))
        .timeout_connect(Some(Duration::from_secs(15)))
        // Statuses are read here: 401 says the token's wrong, which isn't worth retrying.
        .http_status_as_error(false)
        // Followed here, keeping the token for the same server only.
        .max_redirects(0)
        .user_agent("Wavelope")
        .build()
        .into()
}

fn status_error(status: u16, body: &str) -> anyhow::Error {
    if matches!(status, 401 | 403) {
        return Unauthorized.into();
    }
    let body: String = body.chars().take(300).collect();
    HttpStatus { status, body }.into()
}

/// An answer's body as text, up to `limit` bytes (`TooLarge` past it), whatever in it isn't
/// UTF-8 replaced: one bad byte in a message mustn't stop the sync.
fn text(response: &mut ureq::http::Response<ureq::Body>, limit: u64) -> Result<String> {
    let body = (response.body_mut().with_config())
        .limit(limit)
        .read_to_vec();
    match body {
        // ureq's own `lossy_utf8` is for `text/…` alone, and this is JSON.
        Ok(bytes) => Ok(String::from_utf8(bytes)
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())),
        Err(ureq::Error::BodyExceedsLimit(limit)) => Err(TooLarge(limit).into()),
        Err(error) => Err(error.into()),
    }
}

/// What an upload's answer says: its blob's id.
fn uploaded(mut response: ureq::http::Response<ureq::Body>) -> Result<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Uploaded {
        blob_id: String,
    }
    let status = response.status().as_u16();
    let text = text(&mut response, LARGEST_ANSWER)?;
    if !(200..300).contains(&status) {
        return Err(status_error(status, &text));
    }
    Ok(serde_json::from_str::<Uploaded>(&text)?.blob_id)
}

impl Client {
    /// Finds the session for `server` (a server's address, `https://api.fastmail.com`, whose
    /// `/.well-known/jmap` leads to it, or the session's own URL) and signs in with `token`.
    pub fn connect(server: &str, token: &str) -> Result<Self> {
        anyhow::ensure!(
            !crate::off_screen(),
            "no network while the UI's tested off screen"
        );
        let authorization = format!("Bearer {}", token.trim());
        let server = server.trim().trim_end_matches('/');
        validate_server(server)?;
        let agent = agent(server, Some(TIMEOUT));
        let has_path = server.len() > origin(server).len();
        let mut url = if has_path {
            server.to_string()
        } else {
            format!("{server}/.well-known/jmap")
        };
        for _ in 0..=REDIRECTS {
            let mut response = agent
                .get(&url)
                .header("Authorization", &authorization)
                .header("Accept", "application/json")
                .call()
                .with_context(|| format!("reaching {url}"))?;
            let status = response.status().as_u16();
            if (300..400).contains(&status) {
                let location = (response.headers().get("location"))
                    .and_then(|location| location.to_str().ok())
                    .context("a redirect without a location")?;
                let next = resolve(&url, location);
                anyhow::ensure!(
                    origin(&next) == origin(&url),
                    "the session is at another server ({next}): give that address"
                );
                url = next;
                continue;
            }
            let body = text(&mut response, LARGEST_ANSWER)?;
            if status != 200 {
                return Err(status_error(status, &body));
            }
            let mut session: Session =
                serde_json::from_str(&body).context("reading the session")?;
            for field in [
                &mut session.api_url,
                &mut session.download_url,
                &mut session.upload_url,
                &mut session.event_source_url,
            ] {
                if !field.is_empty() {
                    *field = session_endpoint(&url, field)?;
                }
            }
            let account = session.mail_account()?;
            return Ok(Client {
                agent,
                stream: self::agent(server, None),
                authorization,
                session,
                account,
                largest_answer: LARGEST_ANSWER,
            });
        }
        bail!("too many redirects finding the session")
    }

    /// How many objects one `/get` may ask for (`maxObjectsInGet`).
    pub fn max_get(&self) -> usize {
        self.session.core_limit("maxObjectsInGet", 50)
    }

    /// How many objects one `/set` may change (`maxObjectsInSet`).
    pub fn max_set(&self) -> usize {
        self.session.core_limit("maxObjectsInSet", 50)
    }

    /// Whether the account can send (`urn:ietf:params:jmap:submission`).
    pub fn can_submit(&self) -> bool {
        self.session.can_submit(&self.account)
    }

    /// Whether the account can't be changed (`isReadOnly`): changes made here stay here.
    pub fn read_only(&self) -> bool {
        self.session.read_only(&self.account)
    }

    /// What the token may do with the account.
    pub fn access(&self) -> Access {
        self.session.access(&self.account)
    }

    /// One request of `calls` (each `call(…)`), its answers by their ids.
    pub fn request(&self, calls: Vec<Value>) -> Result<Responses> {
        let body = request_body(&self.session, calls);
        let mut response = self
            .agent
            .post(&self.session.api_url)
            .header("Authorization", &self.authorization)
            .header("Content-Type", "application/json")
            .send(serde_json::to_vec(&body)?)
            .context("reaching the server")?;
        let status = response.status().as_u16();
        let text = text(&mut response, self.largest_answer)?;
        if status != 200 {
            return Err(status_error(status, &text));
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Answer {
            method_responses: Vec<(String, Value, String)>,
        }
        let answer: Answer = serde_json::from_str(&text).context("reading the answer")?;
        Ok(Responses {
            responses: answer.method_responses,
        })
    }

    /// A blob's bytes (an attachment, an inline image), as `name` of `kind`, counting them in
    /// `progress` as they come.
    pub fn download(
        &self,
        blob: &str,
        name: &str,
        kind: &str,
        progress: &std::sync::atomic::AtomicU64,
    ) -> Result<Vec<u8>> {
        self.download_from(&self.account, blob, name, kind, progress)
    }

    /// A blob's bytes from `account`: a card's photo, from the address book's.
    pub fn download_from(
        &self,
        account: &str,
        blob: &str,
        name: &str,
        kind: &str,
        progress: &std::sync::atomic::AtomicU64,
    ) -> Result<Vec<u8>> {
        let url = fill(
            &self.session.download_url,
            &[
                ("accountId", account),
                ("blobId", blob),
                ("name", if name.is_empty() { "file" } else { name }),
                (
                    "type",
                    if kind.is_empty() {
                        "application/octet-stream"
                    } else {
                        kind
                    },
                ),
            ],
        );
        let mut response = self
            .stream
            .get(&url)
            .header("Authorization", &self.authorization)
            .call()
            .context("reaching the server")?;
        let status = response.status().as_u16();
        if status != 200 {
            let body = response.body_mut().read_to_string().unwrap_or_default();
            return Err(status_error(status, &body));
        }
        let mut bytes = Vec::new();
        let mut reader = response
            .into_body()
            .into_reader()
            .take(LARGEST_DOWNLOAD + 1);
        let mut chunk = vec![0; 64 * 1024];
        loop {
            let read = reader.read(&mut chunk)?;
            if read == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..read]);
            progress.store(bytes.len() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        anyhow::ensure!(
            bytes.len() as u64 <= LARGEST_DOWNLOAD,
            "larger than {LARGEST_DOWNLOAD} bytes"
        );
        Ok(bytes)
    }

    /// Uploads `data` of `kind`, giving its blob's id: a record's JSON and picture
    /// (`sync/records.rs`), and the mail the tests deliver.
    pub fn upload(&self, data: &[u8], kind: &str) -> Result<String> {
        self.upload_to(&self.account, data, kind)
    }

    /// Uploads `data` of `kind` (a file attached to a message), counting the bytes sent in
    /// `progress` as they go. Gives its blob's id.
    pub fn upload_counting(
        &self,
        data: &[u8],
        kind: &str,
        progress: &std::sync::atomic::AtomicU64,
    ) -> Result<String> {
        /// `data`, read out in pieces, each counted.
        struct Counting<'a> {
            data: &'a [u8],
            sent: usize,
            progress: &'a std::sync::atomic::AtomicU64,
        }
        impl Read for Counting<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let rest = &self.data[self.sent..];
                let count = rest.len().min(buffer.len()).min(64 * 1024);
                buffer[..count].copy_from_slice(&rest[..count]);
                self.sent += count;
                (self.progress).store(self.sent as u64, std::sync::atomic::Ordering::Relaxed);
                Ok(count)
            }
        }
        let url = fill(&self.session.upload_url, &[("accountId", &self.account)]);
        let mut reader = Counting {
            data,
            sent: 0,
            progress,
        };
        let response = self
            .stream
            .post(&url)
            .header("Authorization", &self.authorization)
            .header("Content-Type", kind)
            // Its length known, it isn't sent in chunks.
            .header("Content-Length", data.len().to_string())
            .send(ureq::SendBody::from_reader(&mut reader))
            .context("reaching the server")?;
        uploaded(response)
    }

    /// Uploads `data` of `kind` to `account`: a card's photo, to the address book's.
    pub fn upload_to(&self, account: &str, data: &[u8], kind: &str) -> Result<String> {
        let url = fill(&self.session.upload_url, &[("accountId", account)]);
        let response = self
            .stream
            .post(&url)
            .header("Authorization", &self.authorization)
            .header("Content-Type", kind)
            .send(data)
            .context("reaching the server")?;
        uploaded(response)
    }

    /// The server's push stream (RFC 8620 §7.3, EventSource) for changes to `types`
    /// (`Email,Mailbox`), with a ping every `ping` seconds; `None` if the server has none.
    pub(crate) fn events(&self, types: &str, ping: u32) -> Result<Option<Events>> {
        if self.session.event_source_url.is_empty() {
            return Ok(None);
        }
        let url = fill(
            &self.session.event_source_url,
            &[
                ("types", types),
                ("closeafter", "no"),
                ("ping", &ping.to_string()),
            ],
        );
        // `fill` encodes the comma between the types, which servers take either way.
        let response = self
            .stream
            .get(&url)
            .header("Authorization", &self.authorization)
            .header("Accept", "text/event-stream")
            .call()
            .context("reaching the push stream")?;
        let status = response.status().as_u16();
        if status != 200 {
            let mut response = response;
            let body = response.body_mut().read_to_string().unwrap_or_default();
            return Err(status_error(status, &body));
        }
        Ok(Some(Events {
            lines: BufReader::new(Box::new(response.into_body().into_reader())),
        }))
    }
}

/// A request's body: what it uses, as far as `session` offers it, and its calls.
fn request_body(session: &Session, calls: Vec<Value>) -> Value {
    json!({ "using": session.using(), "methodCalls": calls })
}

/// `[name, arguments, id]`: one of a request's method calls.
pub fn call(name: &str, arguments: Value, id: &str) -> Value {
    json!([name, arguments, id])
}

/// A request's answers.
pub struct Responses {
    responses: Vec<(String, Value, String)>,
}

impl Responses {
    /// The answer to the call `id`: its arguments, or the method's error.
    pub fn value(&self, id: &str) -> Result<&Value> {
        let (name, arguments, _) = (self.responses.iter())
            .find(|(_, _, call)| call == id)
            .with_context(|| format!("no answer to {id}"))?;
        if name == "error" {
            let error: MethodError = serde_json::from_value(arguments.clone())?;
            return Err(error.into());
        }
        Ok(arguments)
    }

    /// The answer to the call `id`, read as `T`.
    pub fn get<T: DeserializeOwned>(&self, id: &str) -> Result<T> {
        let value = self.value(id)?;
        serde_json::from_value(value.clone()).with_context(|| format!("reading the answer to {id}"))
    }
}

/// The push stream's events, as they come: each a `StateChange` (pings are skipped).
pub(crate) struct Events {
    lines: BufReader<Box<dyn Read + Send>>,
}

impl Events {
    /// The next change the server pushes, waiting for it; `None` once the stream has ended.
    /// Pings and other events are `Some(None)`, so the caller can tell the stream's alive.
    pub(crate) fn next(&mut self) -> Result<Option<Option<StateChange>>> {
        // Bound both a single unterminated line and the sum of all lines in one event.
        const MAX_EVENT: u64 = 1024 * 1024;
        let mut input = self.lines.by_ref().take(MAX_EVENT + 1);
        let mut event = String::new();
        let mut data = String::new();
        loop {
            let mut line = String::new();
            if input.read_line(&mut line)? == 0 {
                return Ok(None);
            }
            anyhow::ensure!(input.limit() > 0, "oversized JMAP push event");
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if event.is_empty() && data.is_empty() {
                    input.set_limit(MAX_EVENT + 1);
                    continue;
                }
                let change = (event == "state" || event.is_empty())
                    .then(|| serde_json::from_str::<StateChange>(&data).ok())
                    .flatten()
                    .filter(|change| change.kind == "StateChange");
                return Ok(Some(change));
            }
            if let Some(value) = line.strip_prefix("event:") {
                event = value.trim().to_string();
            } else if let Some(value) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(value.strip_prefix(' ').unwrap_or(value));
            }
        }
    }
}

/// What changed on the server (RFC 8620 §7.1): for each account, each type's new state.
#[derive(Clone, Debug, Deserialize)]
pub struct StateChange {
    #[serde(rename = "@type")]
    pub kind: String,
    #[serde(default)]
    pub changed: HashMap<String, HashMap<String, String>>,
}

// MARK: Mail's types (RFC 8621)

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mailbox {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub role: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EmailAddress {
    pub name: Option<String>,
    pub email: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BodyPart {
    pub part_id: Option<String>,
    pub blob_id: Option<String>,
    #[serde(default)]
    pub size: u64,
    pub name: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: String,
    pub cid: Option<String>,
    #[serde(default)]
    pub headers: Vec<Header>,
}

impl BodyPart {
    /// Its Content-Type's parameter `name` (`format`, `delsp`), lowercase, if it has it.
    pub fn content_type_parameter(&self, name: &str) -> Option<String> {
        let header = (self.headers.iter())
            .find(|header| header.name.eq_ignore_ascii_case("content-type"))?;
        header.value.split(';').skip(1).find_map(|parameter| {
            let (key, value) = parameter.split_once('=')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().trim_matches('"').to_ascii_lowercase())
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BodyValue {
    pub value: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Email {
    pub id: String,
    pub blob_id: Option<String>,
    pub thread_id: String,
    #[serde(default)]
    pub mailbox_ids: HashMap<String, bool>,
    #[serde(default)]
    pub keywords: HashMap<String, bool>,
    pub received_at: Option<DateTime<Utc>>,
    pub sent_at: Option<DateTime<FixedOffset>>,
    pub message_id: Option<Vec<String>>,
    pub in_reply_to: Option<Vec<String>>,
    pub references: Option<Vec<String>>,
    pub from: Option<Vec<EmailAddress>>,
    pub to: Option<Vec<EmailAddress>>,
    pub cc: Option<Vec<EmailAddress>>,
    pub bcc: Option<Vec<EmailAddress>>,
    pub reply_to: Option<Vec<EmailAddress>>,
    pub subject: Option<String>,
    #[serde(default)]
    pub body_values: HashMap<String, BodyValue>,
    #[serde(default)]
    pub text_body: Vec<BodyPart>,
    #[serde(default)]
    pub html_body: Vec<BodyPart>,
    #[serde(default)]
    pub attachments: Vec<BodyPart>,
    /// Its header section: every field, raw, in the order they're in it (`headers.rs`).
    #[serde(default, deserialize_with = "null_default")]
    pub headers: Vec<Header>,
}

/// What `Email/get` asks for to bring a message in whole.
pub const EMAIL_PROPERTIES: [&str; 22] = [
    "id",
    "blobId",
    "threadId",
    "mailboxIds",
    "keywords",
    "receivedAt",
    "sentAt",
    "messageId",
    "references",
    "from",
    "to",
    "cc",
    "bcc",
    "replyTo",
    "subject",
    "bodyValues",
    "textBody",
    "htmlBody",
    "attachments",
    "size",
    "inReplyTo",
    "headers",
];

/// What it asks of each body part: enough to tell `format=flowed`, an inline image's content id
/// and an attachment's name, type and size.
pub const BODY_PROPERTIES: [&str; 7] =
    ["partId", "blobId", "size", "name", "type", "cid", "headers"];

/// What it asks for to see where a message is now: its mailboxes and keywords.
pub const STATE_PROPERTIES: [&str; 4] = ["id", "threadId", "mailboxIds", "keywords"];

/// `Foo/changes`' answer.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub new_state: String,
    #[serde(default)]
    pub has_more_changes: bool,
    #[serde(default)]
    pub created: Vec<String>,
    #[serde(default)]
    pub updated: Vec<String>,
    #[serde(default)]
    pub destroyed: Vec<String>,
}

/// `Foo/get`'s answer.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Got<T> {
    pub state: String,
    pub list: Vec<T>,
    #[serde(default, deserialize_with = "null_default")]
    pub not_found: Vec<String>,
}

/// `Foo/query`'s answer.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Queried {
    pub ids: Vec<String>,
    /// Another, and what it finds may be too: pages of it no longer fit together.
    #[serde(default)]
    pub query_state: String,
    /// How many the query finds in all, asked for with `calculateTotal`.
    #[serde(default)]
    pub total: Option<usize>,
}

// A server can omit an unused result collection or send it as JSON null.
fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// `Foo/set`'s answer.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Set {
    #[serde(default, deserialize_with = "null_default")]
    pub updated: HashMap<String, Value>,
    #[serde(default, deserialize_with = "null_default")]
    pub created: HashMap<String, Value>,
    #[serde(default, deserialize_with = "null_default")]
    pub destroyed: Vec<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub not_created: HashMap<String, SetError>,
    #[serde(default, deserialize_with = "null_default")]
    pub not_updated: HashMap<String, SetError>,
    #[serde(default, deserialize_with = "null_default")]
    pub not_destroyed: HashMap<String, SetError>,
}

impl Set {
    /// The id of what was created as `key`, if it was.
    pub fn created_id(&self, key: &str) -> Option<&str> {
        self.created.get(key)?["id"].as_str()
    }

    /// Whether `id`, which was to be destroyed, isn't there any more: destroyed now, or before.
    pub fn gone(&self, id: &str) -> bool {
        self.destroyed.iter().any(|destroyed| destroyed == id)
            || (self.not_destroyed.get(id)).is_some_and(|error| error.kind == "notFound")
    }
}

/// Why something wasn't done, as a `Set` answers it (`not_created`…), or that it doesn't say.
pub fn why_not(error: Option<&SetError>) -> String {
    error.map_or_else(|| "the server didn't say why".into(), ToString::to_string)
}

/// A session as Fastmail gives one, for the tests: a token made with `capabilities`, its account
/// (`u1`) `read_only` or not (none for mail without `MAIL` among them). Its URLs are on loopback,
/// at a port nothing answers on.
#[cfg(test)]
pub fn test_session(capabilities: &[&str], read_only: bool) -> Session {
    use serde_json::Map;
    let offered: Map<String, Value> = (capabilities.iter())
        .map(|capability| (capability.to_string(), json!({})))
        .collect();
    let primary: Map<String, Value> = (capabilities.iter())
        .filter(|capability| **capability != CORE)
        .map(|capability| (capability.to_string(), json!("u1")))
        .collect();
    let account_capabilities: Map<String, Value> = (primary.keys())
        .map(|capability| (capability.clone(), json!({})))
        .collect();
    serde_json::from_value(json!({
        "capabilities": offered,
        "accounts": {"u1": {
            "name": "me@example.com", "isPersonal": true, "isReadOnly": read_only,
            "accountCapabilities": account_capabilities,
        }},
        "primaryAccounts": primary,
        "username": "me@example.com",
        "apiUrl": "http://127.0.0.1:9/jmap/api/",
        "downloadUrl": "http://127.0.0.1:9/jmap/download/{accountId}/{blobId}/{name}",
        "uploadUrl": "http://127.0.0.1:9/jmap/upload/{accountId}/",
        "eventSourceUrl": "",
        "state": "s1",
    }))
    .unwrap()
}

#[cfg(test)]
impl Client {
    /// A client for `session` that has signed in to nothing: for what's decided before a request
    /// goes (one that went would find nothing on loopback's port 9).
    pub fn offline(session: Session) -> Self {
        let server = "http://127.0.0.1:9";
        Client {
            agent: agent(server, Some(TIMEOUT)),
            stream: agent(server, None),
            authorization: String::new(),
            account: session.mail_account().expect("a session with mail"),
            session,
            largest_answer: LARGEST_ANSWER,
        }
    }

    /// The same, reading no more of an answer than `limit` bytes.
    pub fn answers_up_to(self, limit: u64) -> Self {
        Client {
            largest_answer: limit,
            ..self
        }
    }
}

#[cfg(test)]
impl Responses {
    /// Answers as a server gives them: `[name, arguments, id]` each.
    pub fn of(responses: Vec<(String, Value, String)>) -> Self {
        Self { responses }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_uses_sending_only_when_the_session_offers_it() {
        let full = test_session(&[CORE, MAIL, SUBMISSION], false);
        assert_eq!(full.using(), [CORE, MAIL, SUBMISSION]);
        let body = request_body(&full, vec![call("Mailbox/get", json!({}), "0")]);
        assert_eq!(body["using"], json!([CORE, MAIL, SUBMISSION]));
        assert_eq!(body["methodCalls"][0][0], "Mailbox/get");

        // A token made without Email submission: its session doesn't offer it, and a request
        // that named it would be refused whole (`unknownCapability`).
        let no_sending = test_session(&[CORE, MAIL], false);
        assert_eq!(no_sending.using(), [CORE, MAIL]);
        let body = request_body(&no_sending, Vec::new());
        assert_eq!(body["using"], json!([CORE, MAIL]));
    }

    #[test]
    fn the_session_says_what_the_token_may_do() {
        let full = test_session(&[CORE, MAIL, SUBMISSION], false);
        assert_eq!(full.mail_account().unwrap(), "u1");
        assert_eq!(
            full.access("u1"),
            Access {
                username: "me@example.com".into(),
                can_send: true,
                read_only: false,
                can_contacts: false,
            }
        );
        let no_sending = test_session(&[CORE, MAIL], false);
        assert!(!no_sending.can_submit("u1"));
        assert!(!no_sending.access("u1").can_send);
        let read_only = test_session(&[CORE, MAIL, SUBMISSION], true);
        assert!(read_only.read_only("u1"));
        assert!(read_only.access("u1").read_only);
        // Offered, but not for the account: it can't send from it.
        let mut elsewhere = test_session(&[CORE, MAIL, SUBMISSION], false);
        (elsewhere
            .accounts
            .get_mut("u1")
            .unwrap()
            .account_capabilities)
            .remove(SUBMISSION);
        assert!(!elsewhere.can_submit("u1"));
        // A session that lists no accounts goes by what it offers.
        let mut unlisted = test_session(&[CORE, MAIL, SUBMISSION], false);
        unlisted.accounts.clear();
        assert!(unlisted.can_submit("u1") && !unlisted.read_only("u1"));
        // Contacts, said in each request, and their account.
        let contacts = test_session(&[CORE, MAIL, SUBMISSION, CONTACTS], false);
        assert_eq!(contacts.using(), [CORE, MAIL, SUBMISSION, CONTACTS]);
        assert_eq!(contacts.contacts_account().as_deref(), Some("u1"));
        assert!(contacts.access("u1").can_contacts);
        assert_eq!(full.contacts_account(), None);
    }

    #[test]
    fn a_session_without_mail_is_a_token_that_cant_read_it() {
        let contacts_only = test_session(&[CORE, "urn:ietf:params:jmap:contacts"], false);
        let error = contacts_only.mail_account().unwrap_err();
        assert!(error.downcast_ref::<NoMail>().is_some());
        assert_eq!(error.to_string(), "the token can't read mail");
    }

    #[test]
    fn set_accepts_null_collections_and_keeps_per_message_null_successes() {
        let set: Set = serde_json::from_value(json!({
            "created": null, "updated": {"M1": null}, "destroyed": null,
            "notCreated": null, "notUpdated": null, "notDestroyed": null
        }))
        .unwrap();
        assert!(set.updated.contains_key("M1"));
        assert!(!set.updated.contains_key("M2"));
        assert!(set.not_updated.is_empty());
    }

    #[test]
    fn credentials_require_secure_transport_except_for_local_testing() {
        let local = "http://127.0.0.1:18080";
        let server = "https://api.example.com";
        assert!(validate_server(local).is_ok());
        assert!(session_endpoint(local, "/download/{blobId}/{name}").is_ok());
        assert!(session_endpoint(server, "https://files.example.com/{accountId}").is_ok());
        assert!(session_endpoint(server, local).is_err());
        for url in [
            "http://example.com",
            "http://localhost.example.com",
            "http://localhost@example.com",
            "https://{name}.example.com",
        ] {
            assert!(validate_server(url).is_err());
            assert!(session_endpoint(server, url).is_err());
        }
    }

    #[test]
    fn push_events_have_a_size_limit() {
        for data in ["x".repeat(1_100_000), "data: 1234567890\n".repeat(65000)] {
            let mut events = Events {
                lines: BufReader::new(Box::new(std::io::Cursor::new(data))),
            };
            assert!(events.next().is_err());
        }
    }

    #[test]
    fn relative_urls_resolve_against_the_session() {
        let base = "http://127.0.0.1:18080/jmap/session";
        assert_eq!(resolve(base, "/jmap/"), "http://127.0.0.1:18080/jmap/");
        assert_eq!(
            resolve(base, "upload/"),
            "http://127.0.0.1:18080/jmap/upload/"
        );
        assert_eq!(
            resolve(base, "https://api.example.com/jmap/api/"),
            "https://api.example.com/jmap/api/"
        );
        assert_eq!(
            resolve("https://api.example.com", "/jmap/session"),
            "https://api.example.com/jmap/session"
        );
        assert_eq!(
            origin("https://api.example.com/jmap"),
            "https://api.example.com"
        );
    }

    #[test]
    fn templates_fill_in_encoded() {
        let url = fill(
            "https://x/download/{accountId}/{blobId}/{name}?accept={type}",
            &[
                ("accountId", "u1"),
                ("blobId", "Gb1"),
                ("name", "plán 1.pdf"),
                ("type", "application/pdf"),
            ],
        );
        assert_eq!(
            url,
            "https://x/download/u1/Gb1/pl%C3%A1n%201.pdf?accept=application%2Fpdf"
        );
    }

    #[test]
    fn a_body_parts_content_type_parameters() {
        let part: BodyPart = serde_json::from_value(json!({
            "type": "text/plain",
            "headers": [{"name": "Content-Type",
                         "value": "text/plain; charset=utf-8; format=\"Flowed\"; DelSp=yes"}]
        }))
        .unwrap();
        assert_eq!(
            part.content_type_parameter("format").as_deref(),
            Some("flowed")
        );
        assert_eq!(part.content_type_parameter("delsp").as_deref(), Some("yes"));
        assert_eq!(
            part.content_type_parameter("charset").as_deref(),
            Some("utf-8")
        );
        assert_eq!(part.content_type_parameter("name"), None);
    }

    #[test]
    fn the_push_stream_gives_state_changes_and_pings() {
        let stream = "event: ping\ndata: {\"interval\":30}\n\n\
                      event: state\ndata: {\"@type\":\"StateChange\",\n\
                      data: \"changed\":{\"c\":{\"Email\":\"s2\"}}}\n\n";
        let mut events = Events {
            lines: BufReader::new(Box::new(std::io::Cursor::new(stream.as_bytes().to_vec()))),
        };
        assert!(matches!(events.next().unwrap(), Some(None)), "a ping");
        let change = events.next().unwrap().unwrap().unwrap();
        assert_eq!(change.changed["c"]["Email"], "s2");
        assert!(events.next().unwrap().is_none(), "the end");
    }

    #[test]
    fn a_method_error_is_kept_with_its_type() {
        let responses = Responses {
            responses: vec![(
                "error".into(),
                json!({"type": "cannotCalculateChanges"}),
                "0".into(),
            )],
        };
        let error = responses.value("0").unwrap_err();
        assert_eq!(
            error.downcast_ref::<MethodError>().unwrap().kind,
            "cannotCalculateChanges"
        );
    }
}
