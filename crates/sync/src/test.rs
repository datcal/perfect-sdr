// SPDX-License-Identifier: MPL-2.0

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use perfect_sdr_logbook::{Fields, Store, new_id};
use serde_json::{Value, json};

use super::folder::spelled;
use super::*;

const FOLDERS: &[&str] = &["logbook", "settings"];

/// A device with a folder that is gone after the test.
struct Device {
    root: PathBuf,
    name: &'static str,
    copier: Copier,
}

impl Device {
    fn new(name: &'static str) -> Self {
        let root = std::env::temp_dir().join(format!("perfect-sdr-sync-{}", new_id()));
        let copier = Copier::new(root.clone(), name);
        Self { root, name, copier }
    }

    fn store(&self) -> Store {
        Store::open(self.root.join("logbook"), self.name).unwrap()
    }

    fn put(&self, id: &str, call: &str) {
        let fields = Fields::from([("CALL".to_string(), call.to_string())]);
        self.store().put(vec![(id.into(), fields)]).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        let store = self.store();
        assert_eq!(store.damaged, 0);
        let mut calls: Vec<String> = store.all().map(|(_, f)| f["CALL"].clone()).collect();
        calls.sort();
        calls
    }

    fn round(&mut self, remote: &mut dyn Remote) -> Copied {
        self.copier.round(remote, FOLDERS).unwrap()
    }

    fn own(&self) -> PathBuf {
        self.root.join(format!("logbook/{}.jsonl", self.name))
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[derive(Default)]
struct Memory {
    files: BTreeMap<String, Vec<u8>>,
    reads: usize,
}

impl Remote for Memory {
    fn list(&mut self, _: &[&str]) -> Result<BTreeMap<String, String>, String> {
        let mark = |(name, content): (&String, &Vec<u8>)| (name.clone(), format!("{content:?}"));
        Ok(self.files.iter().map(mark).collect())
    }

    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        self.reads += 1;
        Ok(self.files[name].clone())
    }

    fn write(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        self.files.insert(name.into(), content.into());
        Ok(())
    }
}

/// Two devices write, change and delete, and see the same in the end.
fn brings_together(remote: &mut dyn Remote) {
    let (mut a, mut b) = (Device::new("aaa-1"), Device::new("bbb-2"));
    a.put("1", "DL0ABC");
    b.put("2", "TA0XYZ");
    assert_eq!(a.round(remote).sent, 1);
    assert_eq!(
        b.round(remote),
        Copied {
            received: 1,
            sent: 1
        }
    );
    a.round(remote);
    assert_eq!(a.calls(), ["DL0ABC", "TA0XYZ"]);
    b.put("1", "DL0ABD");
    a.store().delete(&["2".into()]).unwrap();
    b.round(remote);
    a.round(remote);
    b.round(remote);
    assert_eq!(a.calls(), ["DL0ABD"]);
    assert_eq!(b.calls(), ["DL0ABD"]);
    a.round(remote);
    b.round(remote);
    assert_eq!(a.round(remote), Copied::default());
    assert_eq!(b.round(remote), Copied::default());
}

#[test]
fn devices_come_to_the_same_state() {
    let mut remote = Memory::default();
    brings_together(&mut remote);
    // What has not changed is not read again.
    let mut c = Device::new("ccc-3");
    assert_eq!(c.round(&mut remote).received, 2);
    c.round(&mut remote);
    let reads = remote.reads;
    c.round(&mut remote);
    assert_eq!(remote.reads, reads);
}

#[test]
fn works_through_a_folder() {
    let folder = Device::new("shared");
    let mut remote = Folder::new(&folder.root);
    assert!(remote.list(FOLDERS).is_err(), "it is not there yet");
    std::fs::create_dir_all(&folder.root).unwrap();
    brings_together(&mut remote);
    std::fs::write(
        folder
            .root
            .join("Perfect SDR/logbook/aaa-1 (conflicted copy).jsonl"),
        "x",
    )
    .unwrap();
    assert_eq!(remote.list(FOLDERS).unwrap().len(), 2);
}

/// An iPad shows the folders of some network drives as empty, but opens files whose names it knows.
#[test]
fn works_through_a_folder_that_is_not_listed() {
    let shared = Device::new("shared");
    std::fs::create_dir_all(&shared.root).unwrap();
    let (mut ipad, mut mac) = (Folder::new(&shared.root), Folder::new(&shared.root));
    ipad.lists_nothing = true;
    let (mut a, mut b) = (Device::new("aaa-1"), Device::new("bbb-2"));
    // A file from before the list of names, by a version that did not write it.
    b.put("2", "TA0XYZ");
    b.round(&mut mac);
    std::fs::remove_file(shared.root.join("Perfect SDR/files.txt")).unwrap();
    a.put("1", "DL0ABC");
    a.round(&mut ipad);
    a.round(&mut ipad);
    assert_eq!(a.calls(), ["DL0ABC"]);
    assert!(ipad.problem().is_some(), "it does not say that all is well");
    b.round(&mut mac);
    assert!(mac.problem().is_none());
    a.round(&mut ipad);
    assert!(ipad.problem().is_none());
    assert_eq!(a.calls(), ["DL0ABC", "TA0XYZ"]);
    assert_eq!(b.calls(), ["DL0ABC", "TA0XYZ"]);
    // After a new start, an old copy of the file of another device does not replace the newer one.
    b.put("3", "THREE");
    b.round(&mut mac);
    std::fs::remove_file(shared.root.join("Perfect SDR/files.txt")).unwrap();
    let mut ipad = Folder::new(&shared.root);
    ipad.lists_nothing = true;
    for _ in 0..3 {
        a.round(&mut ipad);
    }
    assert_eq!(a.calls(), ["DL0ABC", "TA0XYZ", "THREE"]);
    assert_eq!(a.round(&mut ipad), Copied::default());
}

#[test]
fn a_device_that_lists_nothing_leaves_the_files_of_others() {
    let shared = Device::new("shared");
    std::fs::create_dir_all(&shared.root).unwrap();
    let (mut ipad, mut mac) = (Folder::new(&shared.root), Folder::new(&shared.root));
    ipad.lists_nothing = true;
    let (mut a, mut b) = (Device::new("aaa-1"), Device::new("bbb-2"));
    a.put("1", "DL0ABC");
    b.put("2", "TA0XYZ");
    b.round(&mut mac);
    a.round(&mut ipad);
    a.round(&mut ipad);
    assert_eq!(a.calls(), ["DL0ABC", "TA0XYZ"]);
    let theirs = shared.root.join("Perfect SDR/logbook/bbb-2.jsonl");
    std::fs::remove_file(&theirs).unwrap();
    a.round(&mut ipad);
    assert!(!theirs.exists());
    b.round(&mut mac);
    assert!(theirs.exists());
}

#[test]
fn an_ipad_that_goes_on_with_old_content_gets_the_new_one() {
    let shared = Device::new("shared");
    std::fs::create_dir_all(&shared.root).unwrap();
    let (mut ipad, mut mac) = (Folder::new(&shared.root), Folder::new(&shared.root));
    ipad.lists_nothing = true;
    ipad.old = Some(Default::default());
    let (mut a, mut b) = (Device::new("aaa-1"), Device::new("bbb-2"));
    a.put("1", "DL0ABC");
    b.put("2", "TA0XYZ");
    b.round(&mut mac);
    let copies = shared.root.join("Perfect SDR/copies");
    assert!(!copies.exists(), "nobody needs them yet");
    a.round(&mut ipad);
    a.round(&mut ipad);
    assert_eq!(a.calls(), ["DL0ABC", "TA0XYZ"]);
    // A version without copies wrote this. The device says what is missing, and its own file is sent all the same.
    let theirs = shared.root.join("Perfect SDR/logbook/bbb-2.jsonl");
    b.put("3", "THREE");
    std::fs::copy(b.own(), &theirs).unwrap();
    a.put("4", "FOUR");
    assert!(a.copier.round(&mut ipad, FOLDERS).is_err());
    b.round(&mut mac);
    assert_eq!(b.calls(), ["DL0ABC", "FOUR", "TA0XYZ", "THREE"]);
    a.round(&mut ipad);
    assert_eq!(a.calls(), ["DL0ABC", "FOUR", "TA0XYZ", "THREE"]);
    // From now on it comes at once, and the old copies go.
    for n in 5..15 {
        b.put(&n.to_string(), "MORE");
        b.round(&mut mac);
        a.round(&mut ipad);
        assert_eq!(a.calls().len(), n);
    }
    assert_eq!(
        std::fs::read(&theirs).unwrap(),
        std::fs::read(b.own()).unwrap()
    );
    b.round(&mut mac);
    assert!(std::fs::read_dir(copies).unwrap().count() <= 6);
}

#[test]
fn a_name_has_many_spellings() {
    let name = "files.txt";
    let all: BTreeSet<String> = (0..256).map(|n| spelled(name, n)).collect();
    assert_eq!(all.len(), 256);
    assert!(all.iter().all(|n| n.eq_ignore_ascii_case(name)));
    assert_eq!(spelled(name, 0), name);
}

#[test]
fn one_bad_file_does_not_stop_the_others() {
    struct Bad(Memory);
    impl Remote for Bad {
        fn list(&mut self, folders: &[&str]) -> Result<BTreeMap<String, String>, String> {
            self.0.list(folders)
        }
        fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
            if name.contains("aaa-1") {
                return Err("bad".into());
            }
            self.0.read(name)
        }
        fn write(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
            self.0.write(name, content)
        }
    }
    let (mut a, mut b) = (Device::new("aaa-1"), Device::new("bbb-2"));
    let mut remote = Bad(Memory::default());
    a.put("1", "DL0ABC");
    b.put("2", "TA0XYZ");
    a.round(&mut remote.0);
    b.round(&mut remote.0);
    let mut c = Device::new("ccc-3");
    c.put("3", "DL0XYZ");
    let told = c.copier.round(&mut remote, FOLDERS);
    assert_eq!(told.unwrap_err(), "bad");
    assert_eq!(c.calls(), ["DL0XYZ", "TA0XYZ"]);
    assert!(remote.0.files.contains_key("logbook/ccc-3.jsonl"));
}

#[test]
fn a_device_with_one_file_can_have_others() {
    let shared = Device::new("shared");
    let folder = shared.root.join("Perfect SDR");
    std::fs::create_dir_all(folder.join("logbook")).unwrap();
    std::fs::create_dir_all(folder.join("settings")).unwrap();
    std::fs::write(folder.join("settings/bbb-2.jsonl"), "{}\n").unwrap();
    std::fs::write(folder.join("files.txt"), "settings/bbb-2.jsonl\n").unwrap();
    let mut ipad = Folder::new(&shared.root);
    ipad.lists_nothing = true;
    assert_eq!(ipad.list(FOLDERS).unwrap().len(), 1);
    // An older version writes its first contact and does not tell the name. The list is gone for a moment.
    std::fs::write(folder.join("logbook/bbb-2.jsonl"), "{}\n").unwrap();
    std::fs::remove_file(folder.join("files.txt")).unwrap();
    assert_eq!(ipad.list(FOLDERS).unwrap().len(), 2);
    let names = std::fs::read_to_string(folder.join("files.txt")).unwrap();
    assert_eq!(names, "logbook/bbb-2.jsonl\nsettings/bbb-2.jsonl\n");
}

#[test]
fn names_in_the_list_are_no_paths() {
    let shared = Device::new("shared");
    let folder = shared.root.join("Perfect SDR");
    std::fs::create_dir_all(folder.join("logbook")).unwrap();
    std::fs::write(shared.root.join("x.jsonl"), "{}\n").unwrap();
    std::fs::write(
        folder.join("files.txt"),
        "logbook/../../x.jsonl\n/etc/hosts\nother/a.jsonl\n\nlogbook/gone.jsonl\n",
    )
    .unwrap();
    let mut remote = Folder::new(&shared.root);
    assert!(remote.list(FOLDERS).unwrap().is_empty());
    std::fs::write(folder.join("files.txt"), "\0\0\0\nsettings/b-2.jsonl\n").unwrap();
    let mut remote = Folder::new(&shared.root);
    remote.write("logbook/a-1.jsonl", b"{}\n").unwrap();
    let names = std::fs::read_to_string(folder.join("files.txt")).unwrap();
    assert_eq!(names, "logbook/a-1.jsonl\nsettings/b-2.jsonl\n");
}

#[test]
fn names_from_outside_are_no_paths() {
    let mut remote = Memory::default();
    for name in [
        "logbook/../../x.jsonl",
        "logbook/..jsonl",
        "logbook/.jsonl",
        "../x.jsonl",
        "other/a.jsonl",
        "logbook/a.txt",
        "a.jsonl",
    ] {
        remote.files.insert(name.into(), b"{}\n".into());
    }
    let mut a = Device::new("aaa-1");
    assert_eq!(a.round(&mut remote), Copied::default());
    assert!(!a.root.exists());
}

#[test]
fn nothing_is_lost_when_a_side_goes_back_in_time() {
    let mut remote = Memory::default();
    let mut a = Device::new("aaa-1");
    a.put("1", "ONE");
    let old = std::fs::read(a.own()).unwrap();
    a.put("2", "TWO");
    a.round(&mut remote);
    // The computer gets a backup back and goes on from there.
    std::fs::write(a.own(), &old).unwrap();
    a.put("3", "THREE");
    a.round(&mut remote);
    assert_eq!(a.calls(), ["ONE", "THREE", "TWO"]);
    let mut b = Device::new("bbb-2");
    b.round(&mut remote);
    assert_eq!(b.calls(), ["ONE", "THREE", "TWO"]);
    // The service gets an old file back.
    remote.files.insert("logbook/aaa-1.jsonl".into(), old);
    b.round(&mut remote);
    assert_eq!(b.calls().len(), 3);
    a.round(&mut remote);
    let mut c = Device::new("ccc-3");
    c.round(&mut remote);
    assert_eq!(c.calls().len(), 3);
    // Everything is gone there, and only another device is running.
    remote.files.clear();
    assert_eq!(b.round(&mut remote).sent, 1);
}

#[test]
fn half_a_line_waits() {
    let mut remote = Memory::default();
    let mut a = Device::new("aaa-1");
    a.put("1", "ONE");
    a.put("2", "TWO");
    a.round(&mut remote);
    let name = "logbook/aaa-1.jsonl";
    let whole = remote.files[name].clone();
    let half = whole[..whole.len() - 9].to_vec();
    remote.files.insert(name.into(), half.clone());
    let mut b = Device::new("bbb-2");
    b.round(&mut remote);
    assert_eq!(b.calls(), ["ONE"]);
    remote.files.insert(name.into(), whole);
    b.round(&mut remote);
    assert_eq!(b.calls(), ["ONE", "TWO"]);
    // The app was stopped while it wrote a line, and then the rest came from the service.
    std::fs::write(a.own(), &half).unwrap();
    a.copier.round(&mut remote, FOLDERS).unwrap();
    assert_eq!(a.store().all().count(), 2);
}

#[test]
fn two_computers_with_the_same_name_do_not_fight() {
    let mut remote = Memory::default();
    // Happens when someone copies the whole folder with the settings to a new computer.
    let (mut a, mut b) = (Device::new("same-1"), Device::new("same-1"));
    a.put("1", "ONE");
    b.put("2", "TWO");
    for _ in 0..3 {
        a.round(&mut remote);
        b.round(&mut remote);
    }
    assert_eq!(a.calls(), ["ONE", "TWO"]);
    assert_eq!(b.calls(), ["ONE", "TWO"]);
    assert_eq!(a.round(&mut remote), Copied::default());
    assert_eq!(b.round(&mut remote), Copied::default());
}

struct Request {
    method: String,
    path: String,
    headers: String,
    body: Vec<u8>,
}

fn read_request(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).ok().filter(|n| *n > 0)?;
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") && headers != "\r\n" {
        reader.read_line(&mut headers).ok().filter(|n| *n > 0)?;
    }
    let headers = headers.to_lowercase();
    let length = headers
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"));
    let mut body = vec![0; length.map_or(0, |l| l.trim().parse().unwrap())];
    reader.read_exact(&mut body).ok()?;
    let mut words = first.split(' ').map(String::from);
    Some(Request {
        method: words.next()?,
        path: words.next()?,
        headers,
        body,
    })
}

/// A server on this computer that answers with status and body, and its address.
fn server(mut answer: impl FnMut(Request) -> (u16, Vec<u8>) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let Some(request) = read_request(&stream) else {
                continue;
            };
            let (status, body) = answer(request);
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&[head.as_bytes(), &body].concat());
        }
    });
    address
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().build().into()
}

/// Files and folders of a pretended WebDAV server.
fn webdav() -> String {
    let mut files: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::from([("/dav".into(), None)]);
    server(move |r| {
        // user:pass word
        if !r
            .headers
            .contains("authorization: basic dxnlcjpwyxnzihdvcmq=")
        {
            return (401, Vec::new());
        }
        let path = r.path.trim_end_matches('/').to_string();
        let parent = path.rsplit_once('/').unwrap().0.to_string();
        match r.method.as_str() {
            "PROPFIND" if !files.contains_key(&path) => (404, Vec::new()),
            "PROPFIND" => {
                let inside = files.iter().filter(|f| f.0.starts_with(&path));
                let list: String = inside
                    .map(|(name, content)| {
                        let mark = content.as_ref().map_or(0, Vec::len);
                        format!("<D:response><D:href>{name}</D:href><D:getetag>{mark}</D:getetag></D:response>")
                    })
                    .collect();
                let text = format!("<D:multistatus xmlns:D=\"DAV:\">{list}</D:multistatus>");
                (207, text.into_bytes())
            }
            "MKCOL" if files.contains_key(&path) => (405, Vec::new()),
            "MKCOL" | "PUT" if !files.contains_key(&parent) => (409, Vec::new()),
            "MKCOL" => {
                files.insert(path, None);
                (201, Vec::new())
            }
            "PUT" => {
                files.insert(path, Some(r.body));
                (201, Vec::new())
            }
            "GET" => match files.get(&path) {
                Some(Some(content)) => (200, content.clone()),
                _ => (404, Vec::new()),
            },
            _ => (400, Vec::new()),
        }
    })
}

#[test]
fn works_through_a_server() {
    let address = webdav() + "/dav/";
    let mut remote = WebDav::new(&agent(), &address, "user", "pass word").unwrap();
    brings_together(&mut remote);
    let mut wrong = WebDav::new(&agent(), &address, "user", "wrong").unwrap();
    assert!(wrong.list(FOLDERS).unwrap_err().contains("password"));
    let mut wrong = WebDav::new(&agent(), &(address + "x"), "user", "pass word").unwrap();
    assert!(wrong.list(FOLDERS).unwrap_err().contains("address"));
    assert!(WebDav::new(&agent(), "http://example.org/dav", "user", "x").is_err());
}

#[derive(Default)]
struct Google {
    files: Vec<(String, Vec<u8>)>,
    challenge: String,
    revoked: bool,
    tokens: usize,
}

/// A pretended Google with sign-in and Drive.
fn google() -> (Addresses, Client, Arc<Mutex<Google>>) {
    let google = Arc::new(Mutex::new(Google::default()));
    let state = google.clone();
    let address = server(move |r| {
        let mut g = state.lock().unwrap();
        let body = String::from_utf8_lossy(&r.body).into_owned();
        let ok = |value: Value| (200, value.to_string().into_bytes());
        if r.path == "/token" {
            let field = |name: &str| {
                let pair = body
                    .split('&')
                    .find_map(|p| p.strip_prefix(&format!("{name}=")));
                pair.unwrap_or("").to_string()
            };
            assert_eq!(field("client_id"), "app");
            assert_eq!(field("client_secret"), "hush");
            let good = match field("grant_type").as_str() {
                "authorization_code" => {
                    use base64::Engine;
                    let digest = ring::digest::digest(
                        &ring::digest::SHA256,
                        field("code_verifier").as_bytes(),
                    );
                    let challenge = base64::prelude::BASE64_URL_SAFE_NO_PAD.encode(digest);
                    challenge == g.challenge && field("code") == "4%2Fcode"
                }
                _ => field("refresh_token") == "lasting" && !g.revoked,
            };
            if !good {
                return (400, br#"{"error":"invalid_grant"}"#.into());
            }
            g.tokens += 1;
            return ok(json!({
                "access_token": format!("short-{}", g.tokens), "expires_in": 3599, "refresh_token": "lasting",
                "scope": "https://www.googleapis.com/auth/drive.appdata",
            }));
        }
        if !r
            .headers
            .contains(&format!("authorization: bearer short-{}\r\n", g.tokens))
        {
            return (401, b"{}".into());
        }
        let id = |path: &str| -> usize {
            let id = path.rsplit('/').next().unwrap();
            id.split('?').next().unwrap().parse().unwrap()
        };
        match r.method.as_str() {
            "GET" if r.path.starts_with("/drive/v3/files?") => {
                assert!(r.path.contains("spaces=appDataFolder"));
                // One file on each page.
                let page: usize = r
                    .path
                    .split_once("pageToken=")
                    .map_or(0, |p| p.1.parse().unwrap());
                let file = g.files.get(page).map(|(name, content)| {
                    json!({
                        "id": page.to_string(), "name": name, "size": content.len().to_string(),
                        "md5Checksum": format!("{}", content.len()),
                    })
                });
                let files: Vec<Value> = file.into_iter().collect();
                let next = (page + 1 < g.files.len()).then(|| (page + 1).to_string());
                ok(json!({"files": files, "nextPageToken": next}))
            }
            "GET" => (200, g.files[id(&r.path)].1.clone()),
            "PATCH" => {
                g.files[id(&r.path)].1 = r.body;
                ok(json!({}))
            }
            "POST" => {
                let parts: Vec<&str> = body.split("\r\n").collect();
                let about: Value = serde_json::from_str(parts[3]).unwrap();
                assert_eq!(about["parents"], json!(["appDataFolder"]));
                g.files
                    .push((about["name"].as_str().unwrap().into(), parts[7].into()));
                ok(json!({"id": "x"}))
            }
            _ => (400, b"{}".into()),
        }
    });
    let addresses = Addresses {
        sign_in: format!("{address}/auth"),
        token: format!("{address}/token"),
        drive: address,
    };
    let client = Client {
        id: "app".into(),
        secret: "hush".into(),
    };
    (addresses, client, google)
}

fn visit(address: &str) -> u16 {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    agent.get(address).call().unwrap().status().as_u16()
}

fn part(page: &str, name: &str) -> String {
    let start = page.split_once(&format!("{name}=")).unwrap().1;
    start.split('&').next().unwrap().into()
}

#[test]
fn works_through_google() {
    let (addresses, client, google) = google();
    let sign_in = SignIn::start(&addresses, &client).unwrap();
    let page = sign_in.page.clone();
    assert!(page.contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive.appdata&"));
    google.lock().unwrap().challenge = part(&page, "code_challenge");
    let back = part(&page, "redirect_uri")
        .replace("%3A", ":")
        .replace("%2F", "/");
    let state = part(&page, "state");
    let browser = std::thread::spawn(move || {
        assert_eq!(visit(&format!("{back}/favicon.ico")), 404);
        assert_eq!(visit(&format!("{back}/?state=wrong&code=evil")), 404);
        assert_eq!(
            visit(&format!("{back}/?state={state}&code=4%2Fcode&scope=x")),
            200
        );
    });
    let lasting = sign_in.finish(&agent(), &addresses, &client, || true);
    browser.join().unwrap();
    assert_eq!(lasting.as_deref(), Ok("lasting"));

    let mut drive = Drive::new(&agent(), addresses, client, lasting.unwrap());
    brings_together(&mut drive);
    assert_eq!(google.lock().unwrap().files.len(), 2);
    // An access that ends early is renewed.
    google.lock().unwrap().tokens += 1;
    assert_eq!(drive.list(FOLDERS).unwrap().len(), 2);
    assert!(!drive.lost);
    google.lock().unwrap().revoked = true;
    google.lock().unwrap().tokens += 1;
    assert!(drive.list(FOLDERS).unwrap_err().contains("Sign in again"));
    assert!(drive.lost);
}

#[test]
fn a_refused_sign_in_ends() {
    let (addresses, client, _) = google();
    let sign_in = SignIn::start(&addresses, &client).unwrap();
    let back = part(&sign_in.page, "redirect_uri")
        .replace("%3A", ":")
        .replace("%2F", "/");
    let state = part(&sign_in.page, "state");
    let browser = std::thread::spawn(move || {
        visit(&format!("{back}/?state={state}&error=access_denied"));
    });
    let result = sign_in.finish(&agent(), &addresses, &client, || true);
    browser.join().unwrap();
    assert!(result.unwrap_err().contains("refused"));
    let sign_in = SignIn::start(&addresses, &client).unwrap();
    assert!(
        sign_in
            .finish(&agent(), &addresses, &client, || false)
            .is_err()
    );
}
