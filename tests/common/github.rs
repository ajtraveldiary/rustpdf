//! A pretend GitHub on this PC, with one release.

// Every test file uses a different part of this.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};
use toolkit::update::{Server, Updates};

pub const NEW: &[u8] = b"the new program";
pub const RUNNING: &[u8] = b"the program that is running";

/// How the download goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sending {
    Whole,
    /// The connection is lost halfway.
    Half,
    /// It never ends.
    Endless,
    /// Nothing arrives, but the connection stays.
    Stuck,
}

pub struct GitHub {
    pub address: String,
    /// The status and the text of the answer about the newest release.
    answer: Arc<Mutex<(u16, String)>>,
    pub requests: Arc<AtomicUsize>,
}

impl GitHub {
    pub fn start(sending: Sending) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (answer, requests) = (Arc::new(Mutex::new((404, "{}".to_string()))), Arc::default());
        let github = Self { address, answer: answer.clone(), requests };
        let requests = github.requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                requests.fetch_add(1, Relaxed);
                let answer = answer.lock().unwrap().clone();
                // The app may hang up, which is its right.
                std::thread::spawn(move || respond(stream.unwrap(), &answer, sending).ok());
            }
        });
        github
    }

    /// With a release that is as it should be.
    pub fn with_release(version: &str) -> Self {
        let github = Self::start(Sending::Whole);
        github.publish(version);
        github
    }

    pub fn publish(&self, version: &str) {
        let sum: String = Sha256::digest(NEW).iter().map(|byte| format!("{byte:02x}")).collect();
        self.answer(200, &self.release(version, &self.address, &format!("\"sha256:{sum}\"")));
    }

    pub fn answer(&self, status: u16, text: &str) {
        *self.answer.lock().unwrap() = (status, text.to_string());
    }

    /// What GitHub says about a release. `digest` is JSON.
    pub fn release(&self, version: &str, address: &str, digest: &str) -> String {
        format!(
            r#"{{"tag_name": "v{version}", "draft": false, "assets": [
                {{"name": "notes.txt", "browser_download_url": "{address}/download/notes.txt", "digest": null}},
                {{"name": "toolkit.exe", "browser_download_url": "{address}/download/v{version}/toolkit.exe",
                  "digest": {digest}}}]}}"#
        )
    }

    /// The app at version 1.2.0, in `folder`.
    pub fn updates(&self, folder: &Path) -> Updates {
        let program = program_in(folder);
        std::fs::write(&program, RUNNING).unwrap();
        Updates::new(Server::at(&self.address), program, "1.2.0".parse().unwrap())
    }
}

pub fn program_in(folder: &Path) -> PathBuf {
    folder.join("toolkit.exe")
}

fn respond(mut stream: TcpStream, answer: &(u16, String), sending: Sending) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let request = lines.next().unwrap_or(Ok(String::new()))?;
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    if request.contains("/latest") {
        let (status, text) = answer;
        let length = text.len();
        return write!(
            stream,
            "HTTP/1.1 {status} Answer\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{text}"
        );
    }
    let length = if matches!(sending, Sending::Endless | Sending::Stuck) { 1_000_000 } else { NEW.len() };
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n")?;
    match sending {
        Sending::Whole => stream.write_all(NEW),
        Sending::Half => stream.write_all(&NEW[..NEW.len() / 2]),
        Sending::Stuck => {
            std::thread::sleep(Duration::from_secs(60));
            Ok(())
        }
        Sending::Endless => loop {
            stream.write_all(b"more")?;
            std::thread::sleep(Duration::from_millis(5));
        },
    }
}
