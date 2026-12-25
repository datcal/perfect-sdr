// SPDX-License-Identifier: MPL-2.0

use std::collections::{BTreeMap, HashSet};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use ureq::Agent;
use ureq::http::Request;

use crate::{Remote, answer, is_device_file};

/// A folder on a server that speaks WebDAV, such as Nextcloud, ownCloud, a NAS, Apache or `rclone serve webdav`.
pub struct WebDav {
    agent: Agent,
    /// Without a slash at the end.
    address: String,
    login: Option<String>,
    /// Folders that are known to be there.
    made: HashSet<String>,
}

const QUESTION: &str = r#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:"><prop><getetag/><getlastmodified/><getcontentlength/></prop></propfind>"#;

/// Whether an address without encryption stays at home or in a private network.
pub fn is_private(address: &str) -> bool {
    let host = address
        .split_once("://")
        .map_or(address, |a| a.1)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    // A name before an @ would only pretend to be the host.
    let host = host.rsplit('@').next().unwrap_or_default();
    if let Some(v6) = host.strip_prefix('[') {
        let v6 = v6.split(']').next().unwrap_or_default();
        return v6
            .parse::<std::net::Ipv6Addr>()
            .is_ok_and(|a| a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local());
    }
    let host = host.split(':').next().unwrap_or_default();
    if let Ok(v4) = host.parse::<std::net::Ipv4Addr>() {
        // The last ones are what Tailscale and other private networks use.
        let [a, b, ..] = v4.octets();
        let shared = a == 100 && (64..128).contains(&b);
        return v4.is_loopback() || v4.is_private() || v4.is_link_local() || shared;
    }
    let host = host.to_ascii_lowercase();
    !host.is_empty()
        && (!host.contains('.')
            || [".local", ".lan", ".home.arpa", ".internal"]
                .iter()
                .any(|end| host.ends_with(end)))
}

impl WebDav {
    /// Uses the folder `perfect-sdr` below this address, which has to exist.
    pub fn new(agent: &Agent, address: &str, user: &str, password: &str) -> Result<Self, String> {
        let address = address.trim().trim_end_matches('/');
        let encrypted = address
            .strip_prefix("https://")
            .is_some_and(|a| !a.is_empty());
        if !encrypted && !address.starts_with("http://") {
            return Err("The address of the server must start with https://".into());
        }
        if !encrypted && !is_private(address) {
            return Err(
                "Without https:// everybody on the way could read the password. http:// is only for your own network"
                    .into(),
            );
        }
        let agent = Agent::config_builder()
            .tls_config(agent.config().tls_config().clone())
            .timeout_global(Some(std::time::Duration::from_secs(120)))
            .user_agent(agent.config().user_agent().clone())
            .allow_non_standard_methods(true)
            .http_status_as_error(false)
            // The password must not follow to another place, and only reading would be passed on anyway.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into();
        let login = (!user.is_empty() || !password.is_empty()).then(|| {
            let login = BASE64_STANDARD.encode(format!("{user}:{password}"));
            format!("Basic {login}")
        });
        Ok(Self {
            agent,
            address: format!("{address}/perfect-sdr"),
            login,
            made: HashSet::new(),
        })
    }

    fn ask(
        &self,
        method: &str,
        name: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<(u16, Vec<u8>), String> {
        let slash = if name.is_empty() { "" } else { "/" };
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{slash}{name}", self.address));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some(login) = &self.login {
            request = request.header("Authorization", login);
        }
        let failed = |e: String| format!("The server did not answer: {e}");
        // An empty body as such, because some servers refuse MKCOL and GET with one.
        let result = if body.is_empty() && method != "PUT" {
            let request = request.body(()).map_err(|e| failed(e.to_string()))?;
            self.agent.run(request)
        } else {
            let request = request.body(body).map_err(|e| failed(e.to_string()))?;
            self.agent.run(request)
        };
        let (status, body) = answer(result).map_err(failed)?;
        match status {
            401 | 403 => Err("The server refuses the name or the password".into()),
            507 => Err("The server has no space left".into()),
            300..=399 => {
                Err("The server sends the app to another address. Enter that one instead".into())
            }
            _ => Ok((status, body)),
        }
    }

    fn make(&mut self, folder: &str) -> Result<(), String> {
        if self.made.contains(folder) {
            return Ok(());
        }
        match self.ask("MKCOL", folder, &[], &[])?.0 {
            // The last one: it is there already.
            200..=299 | 405 => {
                self.made.insert(folder.into());
                Ok(())
            }
            404 | 409 => Err("There is no such folder on the server. Check the address".into()),
            status => Err(format!("The server cannot make a folder (error {status})")),
        }
    }
}

/// Name and mark of the files in the answer to a PROPFIND.
fn files(text: &str) -> Result<Vec<(String, String)>, String> {
    let nonsense = "The answer of the server makes no sense. Is it the address for WebDAV?";
    let document = roxmltree::Document::parse(text).map_err(|_| nonsense.to_string())?;
    let is = |n: &roxmltree::Node, name: &str| {
        n.tag_name().namespace() == Some("DAV:") && n.tag_name().name() == name
    };
    if !is(&document.root_element(), "multistatus") {
        return Err(nonsense.into());
    }
    let text = |node: roxmltree::Node, name: &str| {
        let found = node.descendants().find(|n| is(n, name));
        found
            .and_then(|n| n.text())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    Ok(document
        .descendants()
        .filter(|n| is(n, "response"))
        .filter_map(|response| {
            let path = text(response, "href");
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            let mark = ["getetag", "getlastmodified", "getcontentlength"]
                .map(|name| text(response, name))
                .join(" ");
            is_device_file(&name).then_some((name, mark))
        })
        .collect())
}

impl Remote for WebDav {
    fn list(&mut self, folders: &[&str]) -> Result<BTreeMap<String, String>, String> {
        let mut all = BTreeMap::new();
        for folder in folders {
            let headers = [("Depth", "1"), ("Content-Type", "application/xml")];
            let (status, body) = self.ask(
                "PROPFIND",
                &format!("{folder}/"),
                &headers,
                QUESTION.as_bytes(),
            )?;
            match status {
                207 => {
                    for (name, mark) in files(&String::from_utf8_lossy(&body))? {
                        all.insert(format!("{folder}/{name}"), mark);
                    }
                }
                404 | 409 => {
                    // Now, so that a wrong address is noticed even while there is nothing to send.
                    self.made.clear();
                    self.make("")?;
                    self.make(folder)?;
                }
                405 | 501 => return Err("The server does not offer WebDAV at this address".into()),
                _ => return Err(format!("The server cannot list the files (error {status})")),
            }
        }
        Ok(all)
    }

    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        match self.ask("GET", name, &[], &[])? {
            (200, body) => Ok(body),
            (status, _) => Err(format!("The server does not give {name} (error {status})")),
        }
    }

    fn write(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        let headers = [("Content-Type", "application/x-ndjson")];
        match self.ask("PUT", name, &headers, content)?.0 {
            200..=299 => Ok(()),
            status => Err(format!("The server does not take {name} (error {status})")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_only_goes_out_encrypted() {
        for address in [
            "http://127.0.0.1:8080/dav",
            "http://nas/dav",
            "http://nas.local",
            "http://192.168.1.2:5005",
            "http://[fd00::1]:80/x",
            "http://100.100.1.1",
        ] {
            assert!(is_private(address), "{address}");
        }
        for address in [
            "http://example.org",
            "http://nas.local.example.org",
            "http://nas@example.org",
            "http://8.8.8.8",
            "http://100.128.0.1",
            "http://",
            "http://[2001:db8::1]/",
        ] {
            assert!(!is_private(address), "{address}");
        }
    }

    #[test]
    fn reads_the_list_of_a_server() {
        let text = r#"<?xml version="1.0"?>
            <d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
             <d:response><d:href>/dav/perfect-sdr/logbook/</d:href></d:response>
             <d:response><d:href>/dav/perfect-sdr/logbook/0b1f-22.jsonl</d:href><d:propstat><d:prop>
              <d:getetag>&quot;5&quot;</d:getetag></d:prop></d:propstat></d:response>
             <d:response><d:href>/dav/perfect-sdr/logbook/%2e%2e.jsonl</d:href></d:response>
            </d:multistatus>"#;
        assert_eq!(
            files(text).unwrap(),
            [("0b1f-22.jsonl".to_string(), "\"5\"  ".to_string())]
        );
        assert!(files("<html></html>").is_err());
        assert!(files("sorry").is_err());
    }
}
