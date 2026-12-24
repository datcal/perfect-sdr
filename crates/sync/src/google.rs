// SPDX-License-Identifier: MPL-2.0

//! Google Drive, in the hidden folder that belongs to the app.
//!
//! The app asks only for `drive.appdata`. With it, it can see its own files and nothing else in the Drive. Signing in
//! happens in the browser as Google describes it for desktop apps: PKCE, and an answer to a port on this computer.
//! <https://developers.google.com/identity/protocols/oauth2/native-app>

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use ureq::Agent;

use crate::{Remote, answer, escape, is_device_file};

const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";

/// How the app is registered at Google. The secret of a desktop app is part of the app and protects nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub secret: String,
}

#[derive(Clone, Debug)]
pub struct Addresses {
    pub sign_in: String,
    pub token: String,
    pub drive: String,
}

impl Default for Addresses {
    fn default() -> Self {
        Self {
            sign_in: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            drive: "https://www.googleapis.com".into(),
        }
    }
}

fn agent(base: &Agent) -> Agent {
    Agent::config_builder()
        .tls_config(base.config().tls_config().clone())
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent(base.config().user_agent().clone())
        .http_status_as_error(false)
        .build()
        .into()
}

/// Asks for a token. The error is true if signing in again is the only way out.
fn token(
    agent: &Agent,
    address: &str,
    client: &Client,
    form: &[(&str, &str)],
) -> Result<Value, (bool, String)> {
    let mut form = form.to_vec();
    form.push(("client_id", &client.id));
    if !client.secret.is_empty() {
        form.push(("client_secret", &client.secret));
    }
    let failed = |e: String| (false, format!("Google did not answer: {e}"));
    let (status, body) = answer(agent.post(address).send_form(form)).map_err(failed)?;
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    if status == 200 && body["access_token"].is_string() {
        return Ok(body);
    }
    let reason = body["error"].as_str().unwrap_or("no reason given");
    if reason == "invalid_grant" {
        return Err((
            true,
            "The sign-in at Google is no longer valid. Sign in again".into(),
        ));
    }
    Err((
        false,
        format!("Google refuses the sign-in (error {status}, {reason})"),
    ))
}

/// Waits for the person to agree in the browser.
pub struct SignIn {
    listener: TcpListener,
    back: String,
    state: String,
    verifier: String,
    /// The page to open in the browser.
    pub page: String,
}

impl SignIn {
    pub fn start(addresses: &Addresses, client: &Client) -> Result<Self, String> {
        let failed = |e: std::io::Error| format!("Cannot wait for the browser: {e}");
        let listener = TcpListener::bind("127.0.0.1:0").map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let back = format!("http://{}", listener.local_addr().map_err(failed)?);
        let random = || perfect_sdr_logbook::new_id();
        let state = random();
        // 72 characters with 244 random bits; 43 to 128 are allowed.
        let verifier = random() + &random();
        let digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(digest);
        // "consent", because otherwise Google gives no lasting token to someone who has agreed before.
        let page = format!(
            "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={challenge}\
             &code_challenge_method=S256&state={state}&access_type=offline&prompt=consent",
            addresses.sign_in,
            escape(&client.id),
            escape(&back),
            escape(SCOPE),
        );
        Ok(Self {
            listener,
            back,
            state,
            verifier,
            page,
        })
    }

    /// Returns the lasting token. `wanted` is asked again and again whether to go on waiting.
    pub fn finish(
        self,
        base: &Agent,
        addresses: &Addresses,
        client: &Client,
        wanted: impl Fn() -> bool,
    ) -> Result<String, String> {
        let end = Instant::now() + Duration::from_secs(300);
        let code = loop {
            if !wanted() {
                return Err("The sign-in was stopped".into());
            }
            if Instant::now() > end {
                return Err("Nobody signed in within five minutes".into());
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(answer) = self.receive(stream) {
                        break answer?;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("code_verifier", &self.verifier),
            ("redirect_uri", &self.back),
        ];
        let answer = token(&agent(base), &addresses.token, client, &form).map_err(|e| e.1)?;
        // The person can take away the tick for this in the browser.
        let scopes = answer["scope"].as_str().unwrap_or(SCOPE);
        if !scopes.split(' ').any(|s| s == SCOPE) {
            return Err("Google did not allow the app to keep its files in your Drive".into());
        }
        let lasting = answer["refresh_token"].as_str();
        lasting
            .map(String::from)
            .ok_or("Google gave no lasting access".into())
    }

    /// Reads one request of the browser. `None` if it is about something else, such as an icon.
    fn receive(&self, mut stream: TcpStream) -> Option<Result<String, String>> {
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut request = Vec::new();
        let mut part = [0; 1024];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 32 << 10 {
            match stream.read(&mut part) {
                Ok(count) if count > 0 => request.extend_from_slice(&part[..count]),
                _ => return None,
            }
        }
        let text = String::from_utf8_lossy(&request);
        let path = text.split(' ').nth(1)?;
        let values: HashMap<&str, String> = path
            .split_once('?')
            .map_or("", |p| p.1)
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (name, unescape(value)))
            .collect();
        // Any program and any page can call this port, but only Google was told this text.
        let result = if values.get("state") != Some(&self.state) {
            None
        } else if let Some(code) = values.get("code") {
            Some(Ok(code.clone()))
        } else {
            Some(Err("The sign-in at Google was refused".to_string()))
        };
        let (status, words) = match &result {
            Some(Ok(_)) => (
                "200 OK",
                "You can close this page and go back to Perfect SDR.",
            ),
            Some(Err(_)) => (
                "200 OK",
                "Nothing was changed. You can close this page and go back to Perfect SDR.",
            ),
            None => ("404 Not Found", "There is nothing here."),
        };
        let page = format!(
            "<!doctype html><meta charset=utf-8><title>Perfect SDR</title>\
             <body style=\"font:16px sans-serif;margin:15vh auto;max-width:30em\"><h1>Perfect SDR</h1><p>{words}</p>"
        );
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        result
    }
}

fn unescape(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, more @ ..] = rest {
        let hex = more.get(..2).filter(|_| *first == b'%');
        let byte = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        bytes.push(byte.unwrap_or(*first));
        rest = if byte.is_some() { &more[2..] } else { more };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Files with the same name: Drive allows that, and it happens when an answer was lost.
type Ids = HashMap<String, (String, u64)>;

pub struct Drive {
    agent: Agent,
    addresses: Addresses,
    client: Client,
    lasting: String,
    /// What requests need, and until when it is good.
    access: Option<(String, Instant)>,
    ids: Ids,
    /// The person has to sign in again.
    pub lost: bool,
}

impl Drive {
    /// `lasting` comes from [`SignIn::finish`].
    pub fn new(base: &Agent, addresses: Addresses, client: Client, lasting: String) -> Self {
        Self {
            agent: agent(base),
            addresses,
            client,
            lasting,
            access: None,
            ids: HashMap::new(),
            lost: false,
        }
    }

    fn access(&mut self) -> Result<String, String> {
        if let Some((access, end)) = &self.access
            && Instant::now() < *end
        {
            return Ok(access.clone());
        }
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", self.lasting.as_str()),
        ];
        let answer = token(&self.agent, &self.addresses.token, &self.client, &form).map_err(
            |(lost, reason)| {
                self.lost |= lost;
                reason
            },
        )?;
        let access = answer["access_token"].as_str().unwrap_or("").to_string();
        let seconds = answer["expires_in"].as_u64().unwrap_or(3600);
        let end = Instant::now() + Duration::from_secs(seconds.saturating_sub(120));
        self.access = Some((access.clone(), end));
        Ok(access)
    }

    fn ask(
        &mut self,
        method: &str,
        path: &str,
        kind: &str,
        body: Option<&[u8]>,
    ) -> Result<Vec<u8>, String> {
        let address = format!("{}{path}", self.addresses.drive);
        let mut again = true;
        loop {
            let login = format!("Bearer {}", self.access()?);
            let request = ureq::http::Request::builder()
                .method(method)
                .uri(&address)
                .header("Authorization", login);
            let failed = |e: String| format!("Google Drive did not answer: {e}");
            let result = match body {
                Some(body) => {
                    let request = request.header("Content-Type", kind).body(body);
                    self.agent.run(request.map_err(|e| failed(e.to_string()))?)
                }
                None => {
                    let request = request.body(());
                    self.agent.run(request.map_err(|e| failed(e.to_string()))?)
                }
            };
            let (status, body) = answer(result).map_err(failed)?;
            match status {
                200..=299 => return Ok(body),
                401 if again => {
                    self.access = None;
                    again = false;
                }
                _ => {
                    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
                    let reason = body["error"]["message"].as_str().unwrap_or("no reason");
                    return Err(format!("Google Drive: {reason} (error {status})"));
                }
            }
        }
    }
}

impl Remote for Drive {
    fn list(&mut self, folders: &[&str]) -> Result<BTreeMap<String, String>, String> {
        let mut all = BTreeMap::new();
        let mut ids: Ids = HashMap::new();
        let mut next = String::new();
        loop {
            let path = format!(
                "/drive/v3/files?spaces=appDataFolder&pageSize=1000&fields={}{next}",
                escape("nextPageToken,files(id,name,md5Checksum,size)")
            );
            let body = self.ask("GET", &path, "", None)?;
            let body: Value = serde_json::from_slice(&body)
                .map_err(|_| "The answer of Google Drive makes no sense")?;
            for file in body["files"].as_array().into_iter().flatten() {
                let text = |name: &str| file[name].as_str().unwrap_or("");
                let name = text("name");
                let wanted = name.split_once('/').is_some_and(|(folder, file)| {
                    folders.contains(&folder) && is_device_file(file)
                });
                let size = text("size").parse().unwrap_or(0);
                // Of several the longest, which has all lines of the others.
                if wanted && ids.get(name).is_none_or(|old| size > old.1) {
                    ids.insert(name.into(), (text("id").into(), size));
                    let mark = format!("{} {}", text("id"), text("md5Checksum"));
                    all.insert(name.into(), mark);
                }
            }
            match body["nextPageToken"].as_str() {
                Some(token) => next = format!("&pageToken={}", escape(token)),
                None => break,
            }
        }
        self.ids = ids;
        Ok(all)
    }

    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let id = self.ids.get(name).ok_or(format!("{name} is gone"))?;
        let path = format!("/drive/v3/files/{}?alt=media", escape(&id.0));
        self.ask("GET", &path, "", None)
    }

    fn write(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        const KIND: &str = "application/x-ndjson";
        if let Some((id, _)) = self.ids.get(name) {
            let path = format!("/upload/drive/v3/files/{}?uploadType=media", escape(id));
            return self.ask("PATCH", &path, KIND, Some(content)).map(|_| ());
        }
        // No line of a record starts like this, because all of them are JSON objects.
        let border = format!("perfect-sdr-{}", perfect_sdr_logbook::new_id());
        let about = json!({"name": name, "parents": ["appDataFolder"]});
        let mut body = format!(
            "--{border}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{about}\r\n\
             --{border}\r\nContent-Type: {KIND}\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(content);
        body.extend_from_slice(format!("\r\n--{border}--\r\n").as_bytes());
        let kind = format!("multipart/related; boundary={border}");
        let path = "/upload/drive/v3/files?uploadType=multipart&fields=id";
        self.ask("POST", path, &kind, Some(&body)).map(|_| ())
    }
}
