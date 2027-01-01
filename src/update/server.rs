//! Asks GitHub for the newest release of the app, and downloads it.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::UpdateError;

const LATEST: &str = "https://api.github.com/repos/ajtraveldiary/rustpdf/releases/latest";
const DOWNLOADS: &str = "https://github.com/ajtraveldiary/rustpdf/releases/download/";
/// The program in each release. The release workflow gives it this name.
const PROGRAM: &str = "toolkit.exe";

const PATIENCE: Duration = Duration::from_secs(20);
/// Long enough for a slow connection.
const DOWNLOAD_PATIENCE: Duration = Duration::from_secs(30 * 60);
/// Far more than the app needs. It keeps a wrong file from filling the disk.
const MOST_BYTES: u64 = 300 * 1024 * 1024;
const NOT_FOUND: u16 = 404;

/// Where releases come from.
#[derive(Debug, Clone)]
pub struct Server {
    latest: String,
    /// What the address of every download starts with.
    downloads: String,
}

/// A release that can be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    url: String,
    sha256: String,
}

/// What can become of a download. It is decided once.
const RUNNING: u8 = 0;
const CANCELLED: u8 = 1;
const INSTALLING: u8 = 2;

/// How far a download is. Can be used from several threads.
#[derive(Debug, Default)]
pub struct Download {
    done: AtomicU64,
    total: AtomicU64,
    state: AtomicU8,
}

impl Download {
    /// From 0 to 1, or `None` if it is not known.
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        (total > 0).then(|| self.done.load(Ordering::Relaxed) as f32 / total as f32)
    }

    /// Returns whether it was in time. If not, the program is already being replaced.
    pub fn cancel(&self) -> bool {
        self.decide(CANCELLED)
    }

    /// From here on it can't be cancelled.
    pub fn start_installing(&self) -> Result<(), UpdateError> {
        if self.decide(INSTALLING) { Ok(()) } else { Err(UpdateError::Cancelled) }
    }

    fn decide(&self, state: u8) -> bool {
        self.state.compare_exchange(RUNNING, state, Ordering::AcqRel, Ordering::Acquire).is_ok()
    }

    fn check(&self) -> Result<(), UpdateError> {
        if self.state.load(Ordering::Acquire) == CANCELLED { Err(UpdateError::Cancelled) } else { Ok(()) }
    }
}

/// The parts of GitHub's answer that matter here.
#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

impl Server {
    pub fn github() -> Self {
        Self { latest: LATEST.to_string(), downloads: DOWNLOADS.to_string() }
    }

    /// A server that answers like GitHub, for tests.
    pub fn at(address: &str) -> Self {
        Self { latest: format!("{address}/latest"), downloads: format!("{address}/download/") }
    }

    /// The newest release, or `None` if there is none yet.
    pub fn newest(&self) -> Result<Option<Release>, UpdateError> {
        let request = self.agent(PATIENCE).get(&self.latest).header("Accept", "application/vnd.github+json");
        let mut answer = match request.call() {
            Err(ureq::Error::StatusCode(NOT_FOUND)) => return Ok(None),
            answer => answer?,
        };
        let answer = answer.body_mut().read_to_string()?;
        let answer: Answer = serde_json::from_str(&answer).map_err(|_| UpdateError::Unclear)?;
        self.release(answer).map(Some)
    }

    fn release(&self, answer: Answer) -> Result<Release, UpdateError> {
        let version = answer.tag_name.trim_start_matches('v');
        let version = Version::parse(version).map_err(|_| UpdateError::Unclear)?;
        let program = answer.assets.into_iter().find(|asset| asset.name == PROGRAM);
        let program = program.ok_or(UpdateError::Unclear)?;
        // Nothing else than this project's own releases is ever run.
        if !program.browser_download_url.starts_with(&self.downloads) {
            return Err(UpdateError::Unclear);
        }
        let sha256 = program.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:"));
        let sha256 = sha256.ok_or(UpdateError::Unclear)?.to_lowercase();
        Ok(Release { version, url: program.browser_download_url, sha256 })
    }

    /// Writes the program to `file`. Fails unless it is exactly what was published.
    pub fn download(
        &self,
        release: &Release,
        file: &mut impl Write,
        progress: &Download,
    ) -> Result<(), UpdateError> {
        let answer = self.agent(DOWNLOAD_PATIENCE).get(&release.url).call()?;
        let body = answer.into_body();
        progress.total.store(body.content_length().unwrap_or(0), Ordering::Relaxed);
        let mut reader = body.into_with_config().limit(MOST_BYTES).reader();
        let mut sum = Sha256::new();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            progress.check()?;
            let count = reader.read(&mut buffer).map_err(UpdateError::Interrupted)?;
            if count == 0 {
                break;
            }
            sum.update(&buffer[..count]);
            file.write_all(&buffer[..count]).map_err(UpdateError::Install)?;
            progress.done.fetch_add(count as u64, Ordering::Relaxed);
        }
        let sum: String = sum.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        if sum == release.sha256 { Ok(()) } else { Err(UpdateError::Damaged) }
    }

    fn agent(&self, patience: Duration) -> Agent {
        // Windows decides which servers to trust, as it does for a browser.
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        Agent::config_builder()
            .tls_config(tls)
            .https_only(self.latest.starts_with("https://"))
            .user_agent("Toolkit")
            .timeout_connect(Some(PATIENCE))
            .timeout_recv_response(Some(PATIENCE))
            .timeout_global(Some(patience))
            .build()
            .into()
    }
}
