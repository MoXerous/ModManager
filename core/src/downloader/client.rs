//! Queued downloads: concurrency limit, retry, hash verification, resume.
//!
//! Mirrors `download_manager.py` + `artifact_verifier.py` behaviour:
//! `.part` sibling files, verify size then HTML then hashes, atomic commit.
//! Cancel is a *status*, never an error (spec §12): it keeps the `.part`
//! for resume (`F-035`); only verification failure deletes it (`F-034`).

use sha1::Digest as _;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::Semaphore;

use crate::downloader::retry;
use crate::safety::atomic::{self, AtomicError};
use crate::safety::guard;

/// Redirects the old app follows by hand (`downloads.md` §7).
const REDIRECT_CODES: &[u16] = &[301, 302, 303, 307, 308];
const MAX_REDIRECTS: u32 = 10;
/// Pause poll interval (`download_manager.py` sleeps 0.15 s in its pause loop).
const PAUSE_POLL_MS: u64 = 150;
/// HTML sniff window: first bytes after stripping BOM/NUL/whitespace (spec §9).
const HTML_SNIFF_LEN: usize = 1024;

/// What the caller expects, when known.
#[derive(Debug, Clone, Default)]
pub struct DownloadRequest {
    pub url: String,
    pub dest: PathBuf,
    pub expected_size: Option<u64>,
    pub sha1_hex: Option<String>,
    pub sha512_hex: Option<String>,
    /// Tests serve `http://127.0.0.1` (wiremock); production stays https-only.
    pub allow_insecure_loopback: bool,
}

/// Progress phases, mirroring the old `downloading→verifying→committing` states.
///
/// Throttling to 100–250 ms is the Tauri Channel layer's job (§5.7), not
/// core's: this callback fires per chunk so no progress is ever lost here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadPhase {
    Downloading,
    Verifying,
    Committing,
}

#[derive(Debug, Clone, Copy)]
pub struct DownloadProgress {
    pub phase: DownloadPhase,
    pub done: u64,
    pub total: Option<u64>,
}

/// Terminal status. Cancelled carries the `.part` path for resume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStatus {
    Success,
    Skipped,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub status: DownloadStatus,
    pub path: PathBuf,
}

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("invalid url: {0}")]
    InvalidUrl(String),
    #[error("internal: {0}")]
    Internal(&'static str),
    #[error("redirect limit exceeded")]
    RedirectLimit,
    #[error("redirect without location")]
    RedirectNoLocation,
    #[error("http {status}")]
    Http {
        status: u16,
        retry_after: Option<String>,
    },
    #[error("size mismatch")]
    SizeMismatch,
    #[error("hash mismatch")]
    HashMismatch,
    /// `AGENTS.md` §5.5: a provider that supplies no SHA-1/SHA-512 gives us
    /// nothing to verify, so the bytes may never be committed (`F-021`).
    #[error("no SHA-1 or SHA-512 hash was provided; refusing to commit unverified bytes")]
    MissingHash,
    #[error("html rejected")]
    HtmlRejected,
    #[error("not a valid archive")]
    NotArchive,
    #[error("archive is empty")]
    EmptyArchive,
    #[error("not enough disk space")]
    NoSpace,
    #[error("transport: {0}")]
    Transport(String),
    /// `F-038`: a symlink or reparse point sits where the bytes would land.
    #[error("refusing to write through a link or reparse point at {}", .0.display())]
    LinkOrReparse(PathBuf),
    #[error(transparent)]
    Atomic(#[from] AtomicError),
    #[error("io {op} on {}", path.display())]
    Io {
        op: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl DownloadError {
    /// Retryable per downloads.md §6-1, delegating to the spec-pinned policy.
    fn retryable(&self) -> bool {
        match self {
            DownloadError::Transport(_) => retry::should_retry(None),
            DownloadError::Http { status, .. } => retry::should_retry(Some(*status)),
            _ => false,
        }
    }

    fn retry_headers(&self) -> reqwest::header::HeaderMap {
        let mut hm = reqwest::header::HeaderMap::new();
        if let DownloadError::Http {
            retry_after: Some(ra),
            ..
        } = self
        {
            if let Ok(v) = ra.parse() {
                hm.insert(reqwest::header::RETRY_AFTER, v);
            }
        }
        hm
    }
}

pub struct Downloader {
    client: reqwest::Client,
    sem: Arc<Semaphore>,
    policy: retry::RetryPolicy,
    space_probe: fn(&Path) -> std::io::Result<u64>,
}

impl Downloader {
    pub fn new(concurrency: usize) -> Result<Self, DownloadError> {
        Self::with_policy(concurrency, retry::RetryPolicy::default())
    }

    pub fn with_policy(
        concurrency: usize,
        policy: retry::RetryPolicy,
    ) -> Result<Self, DownloadError> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(crate::USER_AGENT)
            .build()
            .map_err(|_| DownloadError::Internal("client build"))?;
        Ok(Self {
            client,
            // F-039: parallelism clamped to 1–8.
            sem: Arc::new(Semaphore::new(concurrency.clamp(1, 8))),
            policy,
            space_probe: real_free_space,
        })
    }

    #[cfg(test)]
    fn set_space_probe(&mut self, probe: fn(&Path) -> std::io::Result<u64>) {
        self.space_probe = probe;
    }

    pub async fn download(
        &self,
        req: &DownloadRequest,
        on_progress: &mut (dyn FnMut(DownloadProgress) -> ControlFlow<()> + Send),
        is_paused: &(dyn Fn() -> bool + Sync),
    ) -> Result<DownloadOutcome, DownloadError> {
        validate_url(&req.url, req.allow_insecure_loopback)?;
        // AGENTS.md §5.5 / F-021: no hash means no proof. Refuse before the
        // request, so an unverified byte never reaches a `.part` or `dest`.
        // This also covers the batch path: it calls `download()` per item.
        if req.sha1_hex.is_none() && req.sha512_hex.is_none() {
            return Err(DownloadError::MissingHash);
        }
        // F-032/F-033: an existing dest is never silently overwritten.
        let mut req = req.clone();
        if req.dest.exists() {
            if (req.sha1_hex.is_some() || req.sha512_hex.is_some())
                && check_file(&req.dest, &req).await.is_ok()
            {
                return Ok(DownloadOutcome {
                    status: DownloadStatus::Skipped,
                    path: req.dest.clone(),
                });
            }
            req.dest = unique_path(&req.dest);
        }
        // Permit held for the whole download: the concurrency limit.
        let _permit = self
            .sem
            .acquire()
            .await
            .map_err(|_| DownloadError::Internal("semaphore closed"))?;
        let mut attempt: u32 = 0;
        loop {
            attempt += 1;
            match self.try_once(&req, on_progress, is_paused).await {
                Ok(o) => return Ok(o),
                Err(e) if e.retryable() && attempt < self.policy.max_attempts => {
                    let wait = retry::retry_delay_secs(attempt, &e.retry_headers(), &self.policy);
                    // F-036: a long `Retry-After` is exactly when a user
                    // cancels. The backoff sleep must observe the flag on
                    // both sides of it, and answer the same cancelled STATUS
                    // a mid-stream cancel does: the `.part` stays for a
                    // resume, and cancel is never an error (spec §12).
                    if is_paused() {
                        return Ok(cancelled_outcome(&req));
                    }
                    tokio::time::sleep(std::time::Duration::from_secs_f64(wait)).await;
                    if is_paused() {
                        return Ok(cancelled_outcome(&req));
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// One attempt: redirects, resume, stream, verify, commit.
    async fn try_once(
        &self,
        req: &DownloadRequest,
        on_progress: &mut (dyn FnMut(DownloadProgress) -> ControlFlow<()> + Send),
        is_paused: &(dyn Fn() -> bool + Sync),
    ) -> Result<DownloadOutcome, DownloadError> {
        use reqwest::header::{CONTENT_LENGTH, LOCATION, RANGE};
        use reqwest::StatusCode;

        let part = atomic::part_path(&req.dest);
        // Spec §8 path guard (F-038): the ancestors are part of the path the
        // bytes travel through. A junction planted at `mods/` redirects every
        // file written "inside" it, so every component on the way is judged —
        // the whole-path walk the old app ran before each write.
        if let Some(link) = guard::link_in_ancestors(&req.dest) {
            return Err(DownloadError::LinkOrReparse(link));
        }
        if let Some(parent) = req.dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io_err("create_dir", parent, e))?;
        }
        // Spec §8 path guard (F-038), defence in depth: a link or reparse
        // point at the part path is refused before the resume reads, never
        // followed. `open_part_guarded` checks the path again and then the
        // opened handle itself.
        if guard::is_link_or_reparse(&part) {
            return Err(DownloadError::LinkOrReparse(part));
        }
        // Resume state from the existing `.part` (F-035): oversized part is
        // discarded, matching part proceeds to verification below.
        let mut resumed: u64 = 0;
        if let Ok(m) = std::fs::metadata(&part) {
            let len = m.len();
            match req.expected_size {
                Some(e) if len > e => {
                    return Err(remove_part_quiet(&part, DownloadError::SizeMismatch));
                }
                Some(e) if len == e && e > 0 => {
                    return self.verify_and_commit(req, None, on_progress).await;
                }
                _ => resumed = len,
            }
        }
        // Disk preflight is advisory (TOCTOU): unknown size skips the check.
        if let Some(e) = req.expected_size {
            if e > resumed {
                let free =
                    (self.space_probe)(&req.dest).map_err(|e| io_err("space", &req.dest, e))?;
                if free < e - resumed {
                    return Err(DownloadError::NoSpace);
                }
            }
        }
        // Manual redirect loop: every hop is validated before requesting.
        let mut cur = validate_url(&req.url, req.allow_insecure_loopback)?;
        let mut response;
        let mut hops: u32 = 0;
        let mut restarted_416 = false;
        // 416 restart re-enters the request without Range (F-026 pattern).
        let mut want_range = resumed;
        'request: loop {
            let mut rb = self.client.get(cur.clone());
            if want_range > 0 {
                rb = rb.header(RANGE, format!("bytes={want_range}-"));
            }
            let resp = rb.send().await.map_err(transport)?;
            let status = resp.status();
            if REDIRECT_CODES.contains(&status.as_u16()) {
                let loc = resp
                    .headers()
                    .get(LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or(DownloadError::RedirectNoLocation)?;
                hops += 1;
                if hops >= MAX_REDIRECTS {
                    return Err(DownloadError::RedirectLimit);
                }
                cur = cur
                    .join(loc)
                    .map_err(|_| DownloadError::InvalidUrl(loc.to_string()))?;
                validate_url(cur.as_str(), req.allow_insecure_loopback)?;
                continue;
            }
            if status == StatusCode::RANGE_NOT_SATISFIABLE {
                if want_range > 0 && !restarted_416 {
                    restarted_416 = true;
                    match std::fs::remove_file(&part) {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => return Err(io_err("remove", &part, e)),
                    }
                    want_range = 0;
                    resumed = 0;
                    continue 'request;
                }
                return Err(remove_part_quiet(&part, DownloadError::SizeMismatch));
            }
            response = resp;
            break;
        }
        let status = response.status();
        if !(status.is_success()) {
            return Err(DownloadError::Http {
                status: status.as_u16(),
                retry_after: header_str(response.headers(), reqwest::header::RETRY_AFTER),
            });
        }
        if want_range > 0 && status != StatusCode::PARTIAL_CONTENT {
            // Server ignored Range: restart from zero, never append blindly.
            // The full body in hand IS the fresh start: truncate and stream it.
            match std::fs::remove_file(&part) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io_err("remove", &part, e)),
            }
            resumed = 0;
        }
        if want_range == 0 && status == StatusCode::PARTIAL_CONTENT {
            return Err(DownloadError::Http {
                status: status.as_u16(),
                retry_after: None,
            });
        }
        // HTML is rejected before hashing (spec §7): header here, bytes at verify.
        if is_html_response(response.headers()) {
            return Err(remove_part_quiet(&part, DownloadError::HtmlRejected));
        }
        let total = req.expected_size.or_else(|| {
            response
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .map(|n| n + resumed)
        });
        let content_type = header_str(response.headers(), reqwest::header::CONTENT_TYPE);
        // Stream: append (resume) or create, hashing while writing, one pass.
        let mut file = open_part_guarded(&part, resumed > 0)?;
        let mut sha1 = sha1::Sha1::new();
        let mut sha512 = sha2::Sha512::new();
        if resumed > 0 {
            // Pre-hash existing bytes or the resumed digest is wrong by construction.
            let existing: Vec<u8> = std::fs::read(&part).map_err(|e| io_err("read", &part, e))?;
            sha1.update(&existing);
            sha512.update(&existing);
        }
        let mut done = resumed;
        while let Some(bytes) = response.chunk().await.map_err(transport)? {
            while is_paused() {
                tokio::time::sleep(std::time::Duration::from_millis(PAUSE_POLL_MS)).await;
                if on_progress(DownloadProgress {
                    phase: DownloadPhase::Downloading,
                    done,
                    total,
                })
                .is_break()
                {
                    drop(file);
                    return Ok(DownloadOutcome {
                        status: DownloadStatus::Cancelled,
                        path: part.clone(),
                    });
                }
            }
            use std::io::Write;
            file.write_all(&bytes)
                .map_err(|e| io_err("write", &part, e))?;
            sha1.update(&bytes);
            sha512.update(&bytes);
            done += bytes.len() as u64;
            if let Some(e) = req.expected_size {
                if done > e {
                    drop(file);
                    return Err(remove_part_quiet(&part, DownloadError::SizeMismatch));
                }
            }
            if on_progress(DownloadProgress {
                phase: DownloadPhase::Downloading,
                done,
                total,
            })
            .is_break()
            {
                drop(file);
                return Ok(DownloadOutcome {
                    status: DownloadStatus::Cancelled,
                    path: part.clone(),
                });
            }
        }
        drop(file);
        // Re-hash from disk would double I/O; the stream hashers above already
        // cover exactly the landed bytes — verify consumes them via check.
        self.verify_streamed(req, content_type, done, sha1, sha512, on_progress)
            .await
    }

    /// Verify streamed bytes (size, HTML, hashes) and commit.
    async fn verify_streamed(
        &self,
        req: &DownloadRequest,
        content_type: Option<String>,
        done: u64,
        sha1: sha1::Sha1,
        sha512: sha2::Sha512,
        on_progress: &mut (dyn FnMut(DownloadProgress) -> ControlFlow<()> + Send),
    ) -> Result<DownloadOutcome, DownloadError> {
        use sha1::Digest as _;
        let part = atomic::part_path(&req.dest);
        let total = req.expected_size;
        if on_progress(DownloadProgress {
            phase: DownloadPhase::Verifying,
            done,
            total,
        })
        .is_break()
        {
            return Ok(DownloadOutcome {
                status: DownloadStatus::Cancelled,
                path: part.clone(),
            });
        }
        if let Some(e) = req.expected_size {
            if done != e {
                return Err(remove_part_quiet(&part, DownloadError::SizeMismatch));
            }
        }
        if let Some(ct) = content_type {
            if is_html_content_type(&ct) {
                return Err(remove_part_quiet(&part, DownloadError::HtmlRejected));
            }
        }
        // Byte sniff on the landed head: chunking-agnostic (spec §9: 1024 B).
        let head: Vec<u8> = tokio::task::spawn_blocking({
            let part = part.clone();
            move || read_head(&part)
        })
        .await
        .map_err(|_| DownloadError::Internal("hash task"))?
        .map_err(|e| io_err("read", &part, e))?;
        if is_html_bytes(&head) {
            return Err(remove_part_quiet(&part, DownloadError::HtmlRejected));
        }
        if let Some(want) = &req.sha1_hex {
            if hex_of(sha1.finalize()) != want.to_lowercase() {
                return Err(remove_part_quiet(&part, DownloadError::HashMismatch));
            }
        }
        if let Some(want) = &req.sha512_hex {
            if hex_of(sha512.finalize()) != want.to_lowercase() {
                return Err(remove_part_quiet(&part, DownloadError::HashMismatch));
            }
        }
        // spec §9 steps 6-7: suffix-gated archive sanity before commit.
        let gate = {
            let part = part.clone();
            let dest = req.dest.clone();
            tokio::task::spawn_blocking(move || check_archive(&part, &dest))
                .await
                .map_err(|_| DownloadError::Internal("hash task"))?
        };
        if let Err(e) = gate {
            return Err(remove_part_quiet(&part, e));
        }
        if on_progress(DownloadProgress {
            phase: DownloadPhase::Committing,
            done,
            total,
        })
        .is_break()
        {
            return Ok(DownloadOutcome {
                status: DownloadStatus::Cancelled,
                path: part.clone(),
            });
        }
        atomic::commit_part(&part, &req.dest)?;
        Ok(DownloadOutcome {
            status: DownloadStatus::Success,
            path: req.dest.clone(),
        })
    }

    /// Verify an existing complete `.part` (resume-skip path) or dest file.
    async fn verify_and_commit(
        &self,
        req: &DownloadRequest,
        content_type: Option<String>,
        on_progress: &mut (dyn FnMut(DownloadProgress) -> ControlFlow<()> + Send),
    ) -> Result<DownloadOutcome, DownloadError> {
        let part = atomic::part_path(&req.dest);
        let (len, sha1hex, sha512hex, head) = tokio::task::spawn_blocking({
            let part = part.clone();
            move || hash_file(&part)
        })
        .await
        .map_err(|_| DownloadError::Internal("hash task"))?
        .map_err(|e| io_err("read", &part, e))?;
        if on_progress(DownloadProgress {
            phase: DownloadPhase::Verifying,
            done: len,
            total: req.expected_size,
        })
        .is_break()
        {
            return Ok(DownloadOutcome {
                status: DownloadStatus::Cancelled,
                path: part.clone(),
            });
        }
        if let Some(e) = req.expected_size {
            if len != e {
                return Err(remove_part_quiet(&part, DownloadError::SizeMismatch));
            }
        }
        if let Some(ct) = content_type {
            if is_html_content_type(&ct) {
                return Err(remove_part_quiet(&part, DownloadError::HtmlRejected));
            }
        }
        if is_html_bytes(&head) {
            return Err(remove_part_quiet(&part, DownloadError::HtmlRejected));
        }
        if let Some(want) = &req.sha1_hex {
            if sha1hex != want.to_lowercase() {
                return Err(remove_part_quiet(&part, DownloadError::HashMismatch));
            }
        }
        if let Some(want) = &req.sha512_hex {
            if sha512hex != want.to_lowercase() {
                return Err(remove_part_quiet(&part, DownloadError::HashMismatch));
            }
        }
        // spec §9 steps 6-7: suffix-gated archive sanity before commit.
        let gate = {
            let part = part.clone();
            let dest = req.dest.clone();
            tokio::task::spawn_blocking(move || check_archive(&part, &dest))
                .await
                .map_err(|_| DownloadError::Internal("hash task"))?
        };
        if let Err(e) = gate {
            return Err(remove_part_quiet(&part, e));
        }
        if on_progress(DownloadProgress {
            phase: DownloadPhase::Committing,
            done: len,
            total: req.expected_size,
        })
        .is_break()
        {
            return Ok(DownloadOutcome {
                status: DownloadStatus::Cancelled,
                path: part.clone(),
            });
        }
        atomic::commit_part(&part, &req.dest)?;
        Ok(DownloadOutcome {
            status: DownloadStatus::Success,
            path: req.dest.clone(),
        })
    }
}

/// Hash a file in a blocking thread: returns (len, sha1hex, sha512hex, head).
fn hash_file(part: &Path) -> std::io::Result<(u64, String, String, Vec<u8>)> {
    let mut f = std::fs::File::open(part)?;
    let mut sha1 = sha1::Sha1::new();
    let mut sha512 = sha2::Sha512::new();
    let mut buf = [0u8; 65536];
    let mut len = 0u64;
    let mut head = Vec::new();
    loop {
        use std::io::Read;
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sha1.update(&buf[..n]);
        sha512.update(&buf[..n]);
        if head.len() < HTML_SNIFF_LEN {
            head.extend_from_slice(&buf[..n.min(HTML_SNIFF_LEN - head.len())]);
        }
        len += n as u64;
    }
    Ok((
        len,
        hex_of(sha1.finalize()),
        hex_of(sha512.finalize()),
        head,
    ))
}

/// First bytes of a file for the HTML sniff.
fn read_head(part: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(part)?;
    let mut head = vec![0u8; HTML_SNIFF_LEN];
    let mut got = 0;
    while got < HTML_SNIFF_LEN {
        let n = f.read(&mut head[got..])?;
        if n == 0 {
            break;
        }
        got += n;
    }
    head.truncate(got);
    Ok(head)
}

/// Pure existence + content check for the F-032 skip path (never deletes).
async fn check_file(path: &Path, req: &DownloadRequest) -> Result<(), DownloadError> {
    let want_len = req.expected_size;
    let want_sha1 = req.sha1_hex.clone();
    let want_sha512 = req.sha512_hex.clone();
    let owned = path.to_path_buf();
    let (len, sha1hex, sha512hex, _) = tokio::task::spawn_blocking(move || hash_file(&owned))
        .await
        .map_err(|_| DownloadError::Internal("hash task"))?
        .map_err(|e| io_err("read", path, e))?;
    if let Some(e) = want_len {
        if len != e {
            return Err(DownloadError::SizeMismatch);
        }
    }
    if let Some(want) = want_sha1 {
        if sha1hex != want.to_lowercase() {
            return Err(DownloadError::HashMismatch);
        }
    }
    if let Some(want) = want_sha512 {
        if sha512hex != want.to_lowercase() {
            return Err(DownloadError::HashMismatch);
        }
    }
    // Full local verification for the skip path (spec §10.2): suffix-gated
    // archive sanity too — a skipped file is trusted without download.
    check_archive(path, &req.dest)?;
    Ok(())
}

/// First free sibling: `artifact.jar` → `artifact-1.jar` (F-033).
fn unique_path(dest: &Path) -> PathBuf {
    let stem = dest
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "downloaded-mod".to_string());
    let ext = dest
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = dest.parent().unwrap_or(Path::new("."));
    let mut n = 1u32;
    loop {
        let cand = parent.join(format!("{stem}-{n}{ext}"));
        if !cand.exists() && !atomic::part_path(&cand).exists() {
            return cand;
        }
        n += 1;
    }
}

fn real_free_space(path: &Path) -> std::io::Result<u64> {
    // Nearest existing ancestor: the dest itself may not exist yet.
    let mut probe = path;
    while !probe.exists() {
        match probe.parent() {
            Some(p) if p != probe => probe = p,
            _ => break,
        }
    }
    fs2::available_space(probe)
}

fn validate_url(raw: &str, allow_loopback: bool) -> Result<reqwest::Url, DownloadError> {
    let u = reqwest::Url::parse(raw).map_err(|_| DownloadError::InvalidUrl(raw.to_string()))?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err(DownloadError::InvalidUrl(raw.to_string()));
    }
    let host = u
        .host_str()
        .ok_or_else(|| DownloadError::InvalidUrl(raw.to_string()))?;
    match u.scheme() {
        "https" => Ok(u),
        "http" if allow_loopback && is_loopback(host) => Ok(u),
        _ => Err(DownloadError::InvalidUrl(raw.to_string())),
    }
}

/// Loopback is an ADDRESS test, not a name-prefix test: `127.evil.com`
/// starts with `127.` but its owner's DNS points wherever they registered
/// it, so a string prefix would put a plain-HTTP fetch at the mercy of
/// remote data. `localhost` stays accepted as the literal name, the
/// bracketed IPv6 serialization (`[::1]`, per `Url::host_str()`) is
/// unwrapped, and a trailing `:port` is tolerated defensively for callers
/// that pass `host:port` — the production call path (`Url::host_str()`)
/// never includes one.
fn is_loopback(host: &str) -> bool {
    if host == "localhost" {
        return true;
    }
    // Url serializes IPv6 with brackets: `[::1]`, possibly `[::1]:8080`
    // from a non-Url caller. Cut at the closing bracket.
    let candidate = if let Some(rest) = host.strip_prefix('[') {
        match rest.find(']') {
            Some(end) => &rest[..end],
            None => rest,
        }
    } else {
        host
    };
    // Legacy IPv4 spellings (`2130706433`, `0177.0.0.1`, `0x7f.0.0.1`) do
    // not parse as addresses here and are therefore not loopback — an
    // address test, not a spelling test, is the safe default.
    if let Ok(ip) = candidate.parse::<std::net::IpAddr>() {
        return ip.is_loopback();
    }
    // `host:port` fallback: only unambiguous before a printable port, and
    // only permissive for a real loopback address or the literal name.
    if let Some((bare, port)) = candidate.split_once(':') {
        if !port.is_empty() && port.parse::<u16>().is_ok() {
            if bare == "localhost" {
                return true;
            }
            if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
                return ip.is_loopback();
            }
        }
    }
    false
}

/// True when `raw` parses as an absolute URL with no embedded credentials
/// whose host is a loopback *address* (or the literal name `localhost`).
///
/// Only the CLI's hidden `--api-base` test seam uses this, to recognise that
/// the operator pointed this very process at a local test server. It is never
/// applied to a URL that arrived over the network: a provider response is
/// data, and data does not get to choose the transport.
pub fn is_loopback_url(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    url.host_str().is_some_and(is_loopback)
}

/// Suffix-gated archive sanity (spec §9 steps 6-7, F-042): `.jar`, `.mrpack`
/// and `.zip` payloads must parse and contain at least one non-dir member.
fn check_archive(part: &Path, dest: &Path) -> Result<(), DownloadError> {
    let archive_suffix = dest
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .is_some_and(|e| e == "jar" || e == "mrpack" || e == "zip");
    if !archive_suffix {
        return Ok(());
    }
    let file = std::fs::File::open(part).map_err(|e| io_err("open", part, e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| DownloadError::NotArchive)?;
    let inv = crate::safety::inspect::inspect_zip(
        &mut archive,
        &crate::safety::inspect::ArchiveLimits::default(),
    )
    .map_err(|_| DownloadError::NotArchive)?;
    if inv.iter().all(|m| m.is_dir) {
        return Err(DownloadError::EmptyArchive);
    }
    Ok(())
}

fn transport(e: reqwest::Error) -> DownloadError {
    DownloadError::Transport(e.to_string())
}

/// Open the `.part` for writing with the `F-038` guard: the path is checked
/// once more, then the *handle* is opened and validated.
fn open_part_guarded(part: &Path, append: bool) -> Result<std::fs::File, DownloadError> {
    if guard::is_link_or_reparse(part) {
        return Err(DownloadError::LinkOrReparse(part.to_path_buf()));
    }
    open_part_handle(part, append)
}

/// Open, then validate the handle — the half that closes the check/open race
/// (`docs/spec/behaviors/downloads.md` §8): the final component is never
/// followed, and what we hold is inspected before a single byte is written.
fn open_part_handle(part: &Path, append: bool) -> Result<std::fs::File, DownloadError> {
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true)
        .append(append)
        .write(true)
        .truncate(!append);
    // Fail closed (`F-038`): a platform with no verified no-follow flag gets
    // no open at all — opening anyway would follow a planted link silently.
    // `do_not_follow` only ever fails with `UnsupportedPlatform`.
    if guard::do_not_follow(&mut opts).is_err() {
        return Err(DownloadError::Internal(
            "no verified no-follow open flag on this platform; refusing to open unguarded",
        ));
    }
    let file = match opts.open(part) {
        Ok(file) => file,
        Err(e) => {
            // Unix `O_NOFOLLOW` fails the open outright instead of handing
            // back a handle to the link; the path says which we hit.
            if guard::is_link_or_reparse(part) {
                let _ = std::fs::remove_file(part);
                return Err(DownloadError::LinkOrReparse(part.to_path_buf()));
            }
            return Err(io_err("open", part, e));
        }
    };
    if guard::handle_is_link_or_reparse(&file) {
        // Close first: Windows refuses to unlink a file with an open handle.
        drop(file);
        // Best effort: a directory junction is not removable as a file, and
        // that must not mask the refusal.
        let _ = std::fs::remove_file(part);
        return Err(DownloadError::LinkOrReparse(part.to_path_buf()));
    }
    Ok(file)
}

fn header_str(h: &reqwest::header::HeaderMap, k: reqwest::header::HeaderName) -> Option<String> {
    h.get(k)?.to_str().ok().map(|s| s.to_string())
}

fn is_html_response(h: &reqwest::header::HeaderMap) -> bool {
    use reqwest::header::CONTENT_TYPE;
    h.get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(is_html_content_type)
        .unwrap_or(false)
}

fn is_html_content_type(ct: &str) -> bool {
    let mime = ct.split(';').next().unwrap_or("").trim().to_lowercase();
    mime == "text/html" || mime == "application/xhtml+xml"
}

fn is_html_bytes(first: &[u8]) -> bool {
    // Strip BOM + NUL + whitespace, lowercase, check the 4 spec prefixes.
    let mut s = first;
    loop {
        match s.split_first() {
            Some((0xef, r1)) if r1.starts_with(b"\xbb\xbf") => {
                s = &r1[2..];
            }
            Some((0x00 | b' ' | b'\t' | b'\r' | b'\n', rest)) => s = rest,
            _ => break,
        }
    }
    let head = String::from_utf8_lossy(&s[..s.len().min(64)]).to_lowercase();
    head.starts_with("<!doctype html")
        || head.starts_with("<html")
        || head.starts_with("<head")
        || head.starts_with("<body")
}

fn hex_of<D: AsRef<[u8]>>(d: D) -> String {
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn io_err(op: &'static str, path: &Path, source: std::io::Error) -> DownloadError {
    DownloadError::Io {
        op,
        path: path.to_path_buf(),
        source,
    }
}

/// F-036: cancel during the retry backoff is the same terminal STATUS a
/// mid-stream cancel is: the `.part` (if any) stays for a resume, and the
/// caller reports a cancelled batch, not a failed one.
fn cancelled_outcome(req: &DownloadRequest) -> DownloadOutcome {
    DownloadOutcome {
        status: DownloadStatus::Cancelled,
        path: atomic::part_path(&req.dest),
    }
}

/// Delete the `.part` if present, but always report the ORIGINAL error:
/// a locked-file cleanup failure must not mask the verification failure.
fn remove_part_quiet(part: &Path, original: DownloadError) -> DownloadError {
    let _ = std::fs::remove_file(part);
    original
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn setup(server: &MockServer, file: &str) -> (tempfile::TempDir, DownloadRequest) {
        let dir = crate::test_tempdir();
        let req = DownloadRequest {
            url: format!("{}/{}", server.uri(), file),
            dest: dir.path().join(file),
            expected_size: None,
            // A placeholder hash: every request must carry one after the
            // §5.5 guard. Tests that reach verification override it with the
            // real digest of their body; error-path tests never compare it.
            sha1_hex: Some(sha1hex(b"placeholder")),
            sha512_hex: None,
            allow_insecure_loopback: true,
        };
        (dir, req)
    }

    fn go(_p: DownloadProgress) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }

    fn still() -> bool {
        false
    }

    fn sha1hex(data: &[u8]) -> String {
        use sha1::Digest as _;
        let mut h = sha1::Sha1::new();
        h.update(data);
        hex_of(h.finalize())
    }

    #[tokio::test]
    async fn spec_f021_download_without_any_hash_is_refused() {
        // AGENTS.md §5.5: a download with no provider hash has no way to prove
        // the bytes, so nothing may be committed — not even to a `.part`.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/nohash.jar"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"unverified"))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let dir = crate::test_tempdir();
        let req = DownloadRequest {
            url: format!("{}/nohash.jar", server.uri()),
            dest: dir.path().join("nohash.jar"),
            expected_size: Some(10),
            sha1_hex: None,
            sha512_hex: None,
            allow_insecure_loopback: true,
        };
        let dest = req.dest.clone();
        assert!(matches!(
            dl.download(&req, &mut go, &still).await,
            Err(DownloadError::MissingHash)
        ));
        assert!(!dest.exists(), "unverified bytes must never be committed");
        assert!(
            !atomic::part_path(&dest).exists(),
            "not even a resumable part may be created"
        );
        assert_eq!(
            server.received_requests().await.expect("count").len(),
            0,
            "the download must be refused before any request"
        );
    }

    #[tokio::test]
    async fn spec_f021_download_commits_verified() {
        let server = MockServer::start().await;
        let body = b"hello-mods";
        Mock::given(method("GET"))
            .and(path("/a.bin"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(&body[..]))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, mut r) = setup(&server, "a.bin");
        r.expected_size = Some(body.len() as u64);
        r.sha1_hex = Some(sha1hex(body));
        let out = dl.download(&r, &mut go, &still).await.expect("downloads");
        assert_eq!(out.status, DownloadStatus::Success);
        assert_eq!(std::fs::read(&out.path).expect("read"), body);
        assert!(!crate::safety::atomic::part_path(&out.path).exists());
        let received = server.received_requests().await.expect("count");
        assert_eq!(received.len(), 1);
        let ua = received[0]
            .headers
            .get("user-agent")
            .expect("user-agent header");
        assert_eq!(ua.to_str().expect("str"), crate::USER_AGENT);
    }

    #[tokio::test]
    async fn spec_f034_hash_mismatch_deletes_part() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/b.jar"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"corrupt!"))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, mut r) = setup(&server, "b.jar");
        r.sha1_hex = Some("da39a3ee5e6b4b0d3255bfef95601890afd80709".to_string());
        let dest = r.dest.clone();
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::HashMismatch)
        ));
        assert!(!dest.exists());
        assert!(!crate::safety::atomic::part_path(&dest).exists());
    }

    #[tokio::test]
    async fn spec_f035_cancel_keeps_part() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/c.jar"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"0123456789"))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, r) = setup(&server, "c.jar");
        let dest = r.dest.clone();
        let mut cb = |p: DownloadProgress| {
            if p.done > 0 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let out = dl
            .download(&r, &mut cb, &still)
            .await
            .expect("cancel is status");
        assert_eq!(out.status, DownloadStatus::Cancelled);
        assert_eq!(out.path, crate::safety::atomic::part_path(&dest));
        assert!(!dest.exists());
        assert!(crate::safety::atomic::part_path(&dest).exists());
    }

    #[tokio::test]
    async fn spec_f027_no_retry_on_404() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/gone.jar"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, r) = setup(&server, "gone.jar");
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::Http { status: 404, .. })
        ));
        assert_eq!(server.received_requests().await.expect("count").len(), 1);
    }

    #[tokio::test]
    async fn spec_f026_resume_appends_on_206() {
        let server = MockServer::start().await;
        let full = b"0123456789";
        Mock::given(method("GET"))
            .and(path("/d.bin"))
            .and(header("Range", "bytes=5-"))
            .respond_with(ResponseTemplate::new(206).set_body_bytes(&full[5..]))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, mut r) = setup(&server, "d.bin");
        r.sha1_hex = Some(sha1hex(full));
        std::fs::write(crate::safety::atomic::part_path(&r.dest), &full[..5])
            .expect("pre-seed part");
        let out = dl.download(&r, &mut go, &still).await.expect("resumes");
        assert_eq!(out.status, DownloadStatus::Success);
        assert_eq!(std::fs::read(&out.path).expect("read"), full);
    }

    #[tokio::test]
    async fn spec_f026_restart_when_server_ignores_range() {
        let server = MockServer::start().await;
        let full = b"abcdef";
        Mock::given(method("GET"))
            .and(path("/e.bin"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(&full[..]))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, mut r) = setup(&server, "e.bin");
        r.sha1_hex = Some(sha1hex(full));
        std::fs::write(crate::safety::atomic::part_path(&r.dest), b"STALE").expect("pre-seed part");
        let out = dl.download(&r, &mut go, &still).await.expect("restarts");
        assert_eq!(out.status, DownloadStatus::Success);
        assert_eq!(std::fs::read(&out.path).expect("read"), full);
    }

    #[tokio::test]
    async fn spec_f027_retry_after_honored() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/f.bin"))
            .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/f.bin"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"ok"))
            .mount(&server)
            .await;
        let policy = retry::RetryPolicy {
            max_attempts: 2,
            ..Default::default()
        };
        let dl = Downloader::with_policy(2, policy).expect("client");
        let (_dir, mut r) = setup(&server, "f.bin");
        r.sha1_hex = Some(sha1hex(b"ok"));
        let t0 = std::time::Instant::now();
        let out = dl.download(&r, &mut go, &still).await.expect("retries");
        assert_eq!(out.status, DownloadStatus::Success);
        assert!(t0.elapsed() >= std::time::Duration::from_secs(1));
        assert_eq!(server.received_requests().await.expect("count").len(), 2);
    }

    #[tokio::test]
    async fn spec_f036_cancel_during_the_retry_backoff_is_a_cancelled_status() {
        // The flag flips while the backoff sleep is running: the poll AFTER
        // the sleep must end the download, not the retry after it.
        use std::sync::atomic::{AtomicUsize, Ordering};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/rb.bin"))
            .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "30"))
            .mount(&server)
            .await;
        // A short cap on the delay keeps the test fast; the Retry-After of 30
        // is clamped to it, and the point is the poll around the sleep.
        let policy = retry::RetryPolicy {
            max_attempts: 2,
            base_secs: 0.05,
            max_secs: 0.1,
        };
        let dl = Downloader::with_policy(2, policy).expect("client");
        let (_dir, r) = setup(&server, "rb.bin");
        let dest = r.dest.clone();
        static POLLS: AtomicUsize = AtomicUsize::new(0);
        // First poll (before the sleep): still going. Every later poll
        // (after the sleep): cancelled.
        let paused = || POLLS.fetch_add(1, Ordering::SeqCst) >= 1;
        let out = dl
            .download(&r, &mut go, &paused)
            .await
            .expect("cancel is a status");
        assert_eq!(out.status, DownloadStatus::Cancelled);
        // The retry never happened: the backoff poll caught the flip.
        assert_eq!(server.received_requests().await.expect("count").len(), 1);
        assert!(!dest.exists(), "nothing committed after a cancel");
    }

    #[tokio::test]
    async fn spec_f036_a_flag_set_before_the_backoff_poll_cancels_immediately() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/rc.bin"))
            .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "30"))
            .mount(&server)
            .await;
        let policy = retry::RetryPolicy {
            max_attempts: 2,
            ..Default::default()
        };
        let dl = Downloader::with_policy(2, policy).expect("client");
        let (_dir, r) = setup(&server, "rc.bin");
        let paused = || true;
        let out = dl
            .download(&r, &mut go, &paused)
            .await
            .expect("cancel is a status");
        assert_eq!(out.status, DownloadStatus::Cancelled);
        // One failed attempt, then the pre-sleep poll ends it: no second
        // request, and no backoff sleep at all.
        assert_eq!(server.received_requests().await.expect("count").len(), 1);
    }

    #[tokio::test]
    async fn spec_f031_redirect_limit_reached() {
        let server = MockServer::start().await;
        for i in 0..11 {
            Mock::given(method("GET"))
                .and(path(format!("/r{i}")))
                .respond_with(
                    ResponseTemplate::new(302).insert_header("Location", format!("/r{}", i + 1)),
                )
                .mount(&server)
                .await;
        }
        let dl = Downloader::new(2).expect("client");
        let (_dir, r) = setup(&server, "r0");
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::RedirectLimit)
        ));
    }

    #[tokio::test]
    async fn spec_f023_disk_preflight_blocks() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/g.jar"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"data"))
            .mount(&server)
            .await;
        let mut dl = Downloader::new(2).expect("client");
        dl.set_space_probe(|_| Ok(1));
        let (_dir, mut r) = setup(&server, "g.jar");
        r.expected_size = Some(1_000_000);
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::NoSpace)
        ));
        assert_eq!(server.received_requests().await.expect("count").len(), 0);
    }

    #[tokio::test]
    async fn spec_f030_html_rejected_deletes_part() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/h.html"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Content-Type", "text/html")
                    .set_body_bytes(b"<html>nope</html>"),
            )
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, r) = setup(&server, "h.html");
        let dest = r.dest.clone();
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::HtmlRejected)
        ));
        assert!(!dest.exists());
        assert!(!crate::safety::atomic::part_path(&dest).exists());
    }

    #[tokio::test]
    async fn spec_f030_html_bytes_sniffed_deletes_part() {
        // No HTML content-type: the byte sniff must still catch it.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/sniff.bin"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Content-Type", "application/octet-stream")
                    .set_body_bytes(b"  \n<html><body>nope</body></html>"),
            )
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, r) = setup(&server, "sniff.bin");
        let dest = r.dest.clone();
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::HtmlRejected)
        ));
        assert!(!dest.exists());
        assert!(!crate::safety::atomic::part_path(&dest).exists());
    }

    #[tokio::test]
    async fn spec_f042_download_rejects_empty_archive() {
        let server = MockServer::start().await;
        let empty = {
            let w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            w.finish().expect("fixture").into_inner()
        };
        Mock::given(method("GET"))
            .and(path("/empty.jar"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(empty.clone()))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, mut r) = setup(&server, "empty.jar");
        r.sha1_hex = Some(sha1hex(&empty));
        let dest = r.dest.clone();
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::EmptyArchive)
        ));
        assert!(!dest.exists());
        assert!(!crate::safety::atomic::part_path(&dest).exists());
    }

    #[test]
    fn spec_f031_loopback_is_an_address_not_a_name_prefix() {
        // An address check, not a string prefix: `127.evil.com` starts with
        // `127.` but its owner's DNS points wherever they registered it.
        for good in ["127.0.0.1", "127.5.7.9", "::1", "[::1]", "localhost"] {
            assert!(is_loopback(good), "{good} is loopback");
        }
        for bad in [
            "127.evil.com",
            "127.0.0.1.evil.io",
            "localhostish",
            "example.com",
        ] {
            assert!(!is_loopback(bad), "{bad} is not loopback");
        }
        // Legacy integer and octal-shaped IPv4 spellings are not addresses.
        assert!(!is_loopback("2130706433"));
        assert!(!is_loopback("0177.0.0.1"));
        // A port suffix is tolerated for callers that pass `host:port`.
        assert!(is_loopback("127.0.0.1:8080"));
        assert!(is_loopback("[::1]:8080"));
        assert!(!is_loopback("127.0.0.1.evil.io:8080"));
    }

    #[test]
    fn spec_f031_loopback_url_is_parsed_not_prefix_matched() {
        // The CLI's only plain-HTTP seam is a loopback `--api-base`; it must
        // parse as a URL and pass the same address test, not a prefix.
        assert!(is_loopback_url("http://127.0.0.1:8080/v2"));
        assert!(is_loopback_url("https://[::1]:9090/v2"));
        assert!(is_loopback_url("http://localhost/v2"));
        for bad in [
            "http://127.evil.com/v2",
            "https://127.0.0.1.evil.io/v2",
            "https://api.modrinth.com/v2",
            "http://user:pw@127.0.0.1/v2",
            "not a url",
            "file:///etc/passwd",
        ] {
            assert!(!is_loopback_url(bad), "{bad} is not a loopback URL");
        }
    }

    #[test]
    fn spec_f031_insecure_loopback_never_admits_attacker_domains() {
        // End to end through the real validator: the flag widens the scheme
        // rule to loopback only. Old code let any `127.`-prefixed DNS name
        // through, so `http://127.evil.com` fetched over plain HTTP.
        assert!(validate_url("http://127.0.0.1/x.jar", true).is_ok());
        assert!(validate_url("http://[::1]:9090/x.jar", true).is_ok());
        assert!(validate_url("http://localhost/x.jar", true).is_ok());
        for bad in [
            "http://127.evil.com/x.jar",
            "http://127.0.0.1.evil.io/x.jar",
            "http://example.com/x.jar",
            "file:///etc/passwd",
            "http://user:pw@127.0.0.1/x.jar",
        ] {
            assert!(validate_url(bad, true).is_err(), "{bad} must be refused");
        }
        // And no address-downgrade at all when the flag is false.
        assert!(validate_url("http://127.0.0.1/x.jar", false).is_err());
    }

    #[tokio::test]
    async fn spec_f031_rejects_non_https() {
        let dl = Downloader::new(2).expect("client");
        let dir = crate::test_tempdir();
        let r = DownloadRequest {
            url: "http://example.com/x.jar".to_string(),
            dest: dir.path().join("x.jar"),
            allow_insecure_loopback: false,
            ..Default::default()
        };
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::InvalidUrl(_))
        ));
    }

    #[tokio::test]
    async fn spec_f032_skips_verified_existing() {
        let server = MockServer::start().await;
        let body = b"already-here";
        let dl = Downloader::new(2).expect("client");
        let dir = crate::test_tempdir();
        let dest = dir.path().join("s.bin");
        std::fs::write(&dest, body).expect("pre-seed dest");
        let r = DownloadRequest {
            url: format!("{}/s.bin", server.uri()),
            dest: dest.clone(),
            expected_size: Some(body.len() as u64),
            sha1_hex: Some(sha1hex(body)),
            sha512_hex: None,
            allow_insecure_loopback: true,
        };
        let out = dl.download(&r, &mut go, &still).await.expect("skips");
        assert_eq!(out.status, DownloadStatus::Skipped);
        assert_eq!(out.path, dest);
        assert_eq!(server.received_requests().await.expect("count").len(), 0);
    }

    #[tokio::test]
    async fn spec_f033_unique_name_on_mismatch() {
        let server = MockServer::start().await;
        let body = b"correct-bytes";
        Mock::given(method("GET"))
            .and(path("/u.bin"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(&body[..]))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let dir = crate::test_tempdir();
        let dest = dir.path().join("u.bin");
        std::fs::write(&dest, b"stale-user-bytes").expect("pre-seed dest");
        let r = DownloadRequest {
            url: format!("{}/u.bin", server.uri()),
            dest: dest.clone(),
            expected_size: Some(body.len() as u64),
            sha1_hex: Some(sha1hex(body)),
            sha512_hex: None,
            allow_insecure_loopback: true,
        };
        let out = dl
            .download(&r, &mut go, &still)
            .await
            .expect("downloads aside");
        assert_eq!(out.status, DownloadStatus::Success);
        assert_eq!(out.path, dir.path().join("u-1.bin"));
        assert_eq!(std::fs::read(&out.path).expect("read"), body);
        assert_eq!(
            std::fs::read(&dest).expect("read"),
            b"stale-user-bytes",
            "user file untouched"
        );
    }

    #[test]
    fn spec_f039_concurrency_clamped_1_to_8() {
        let big = Downloader::new(100).expect("client");
        assert_eq!(big.sem.available_permits(), 8);
        let none = Downloader::new(0).expect("client");
        assert_eq!(none.sem.available_permits(), 1);
    }

    #[tokio::test]
    async fn spec_f035_pause_polls_then_proceeds() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/p.bin"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"paused-ok"))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, mut r) = setup(&server, "p.bin");
        r.sha1_hex = Some(sha1hex(b"paused-ok"));
        static POLLS: AtomicUsize = AtomicUsize::new(0);
        let paused = || POLLS.fetch_add(1, Ordering::SeqCst) < 2;
        let out = dl
            .download(&r, &mut go, &paused)
            .await
            .expect("proceeds after pause");
        assert_eq!(out.status, DownloadStatus::Success);
        assert!(POLLS.load(Ordering::SeqCst) >= 2);
    }

    fn zip_bytes(name: &str, data: &[u8]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("fixture");
        use std::io::Write;
        w.write_all(data).expect("fixture");
        w.finish().expect("fixture").into_inner()
    }

    #[tokio::test]
    async fn spec_f042_download_verifies_zip_archive() {
        let server = MockServer::start().await;
        let body = zip_bytes("mod.jar", b"real-zip-content");
        Mock::given(method("GET"))
            .and(path("/v.jar"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(body.clone()))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, mut r) = setup(&server, "v.jar");
        r.sha1_hex = Some(sha1hex(&body));
        let out = dl.download(&r, &mut go, &still).await.expect("valid zip");
        assert_eq!(out.status, DownloadStatus::Success);
        assert_eq!(std::fs::read(&out.path).expect("read"), body);
    }

    /// Where bytes written through a planted link would land.
    enum Landed {
        File(PathBuf),
        // Only the Windows branch of `plant_link` can produce it (the NTFS
        // junction fallback); on Unix the variant is never constructed, and an
        // unused variant is a `dead_code` error under `-D warnings` in CI.
        #[allow(dead_code)]
        Dir(PathBuf),
    }

    /// Plant a link at `at` that points outside the instance directory.
    ///
    /// Unix: a dangling symlink to `outside/victim.bin`. Windows: the same
    /// file symlink when the host grants `SeCreateSymbolicLinkPrivilege`,
    /// otherwise an NTFS **junction** to `outside/` — a junction is a reparse
    /// point too and `FileType::is_symlink` does not report it, so the guard
    /// must not be leaning on `is_symlink` alone. `None` means the host allows
    /// neither, which is this repo's convention for privileged fixtures
    /// (`instances/remove/tests.rs`, `journal/store/tests.rs`).
    fn plant_link(at: &Path, outside: &Path) -> Option<Landed> {
        let victim = outside.join("victim.bin");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&victim, at).ok()?;
            Some(Landed::File(victim))
        }
        #[cfg(windows)]
        {
            if std::os::windows::fs::symlink_file(&victim, at).is_ok() {
                return Some(Landed::File(victim));
            }
            // Junctions need no privilege: `cmd /C mklink /J` succeeds where
            // `symlink_file` is denied.
            let made = std::process::Command::new("cmd")
                .arg("/C")
                .arg("mklink")
                .arg("/J")
                .arg(at)
                .arg(outside)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            made.then(|| Landed::Dir(outside.to_path_buf()))
        }
    }

    /// Plant a DIRECTORY link at `at` pointing at the real directory `dir`.
    ///
    /// Unix: a symlink (needs no privilege). Windows: a directory symlink
    /// when the host grants the privilege, otherwise an NTFS **junction**
    /// via `mklink /J`, which needs none — a junction is a reparse point
    /// `FileType::is_symlink` does not report. `false` = the host allows
    /// neither, the skip convention for privileged fixtures.
    fn plant_dir_link(at: &Path, dir: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir, at).is_ok()
        }
        #[cfg(windows)]
        {
            if std::os::windows::fs::symlink_dir(dir, at).is_ok() {
                return true;
            }
            let made = std::process::Command::new("cmd")
                .arg("/C")
                .arg("mklink")
                .arg("/J")
                .arg(at)
                .arg(dir)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            made
        }
    }

    /// The whole point of the guard: nothing may appear on the far side.
    fn assert_nothing_landed(landed: &Landed) {
        match landed {
            Landed::File(p) => assert!(
                !p.exists(),
                "bytes were written through the link to {}",
                p.display()
            ),
            Landed::Dir(d) => assert_eq!(
                std::fs::read_dir(d).expect("ls outside").count(),
                0,
                "bytes were written through the link into {}",
                d.display()
            ),
        }
    }

    #[tokio::test]
    async fn spec_f038_a_symlink_at_the_destination_is_refused() {
        // End to end through the download path: the `.part` the stream is
        // about to write into is a link pointing outside the instance, so the
        // download must end in the typed refusal with nothing landing beyond
        // the link.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/k.bin"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"payload"))
            .mount(&server)
            .await;
        let dir = crate::test_tempdir();
        let instance = dir.path().join("instance").join("mods");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&instance).expect("instance");
        std::fs::create_dir_all(&outside).expect("outside");
        let r = DownloadRequest {
            url: format!("{}/k.bin", server.uri()),
            dest: instance.join("k.bin"),
            expected_size: None,
            // The §5.5 guard runs first; the link refusal is still the
            // expected error because the hash is present.
            sha1_hex: Some(sha1hex(b"payload")),
            sha512_hex: None,
            allow_insecure_loopback: true,
        };
        let part = crate::safety::atomic::part_path(&r.dest);
        let Some(landed) = plant_link(&part, &outside) else {
            return; // host grants neither a file symlink nor a junction
        };
        let dl = Downloader::new(2).expect("client");
        let err = dl
            .download(&r, &mut go, &still)
            .await
            .expect_err("a link at the part path must be refused");
        assert!(
            matches!(err, DownloadError::LinkOrReparse(ref p) if p == &part),
            "got {err:?}"
        );
        assert_nothing_landed(&landed);
        assert!(!r.dest.exists(), "no artifact was committed");
        assert_eq!(
            server.received_requests().await.expect("count").len(),
            0,
            "the refusal happens before the body is streamed"
        );
    }

    /// The ancestors are part of the write path too: a directory link at
    /// `mods/` redirects every file written "inside" it, junction or not, so
    /// the whole ancestor chain is judged before anything is created.
    #[tokio::test]
    async fn spec_f038_a_link_in_the_destination_ancestors_is_refused() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/m.bin"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"payload"))
            .mount(&server)
            .await;
        let dir = crate::test_tempdir();
        let instance = dir.path().join("instance");
        std::fs::create_dir_all(&instance).expect("instance");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).expect("outside");
        let mods = instance.join("mods");
        if !plant_dir_link(&mods, &outside) {
            return; // host grants neither a directory symlink nor a junction
        }
        let r = DownloadRequest {
            url: format!("{}/m.bin", server.uri()),
            dest: mods.join("m.bin"),
            expected_size: None,
            sha1_hex: Some(sha1hex(b"payload")),
            sha512_hex: None,
            allow_insecure_loopback: true,
        };
        let dl = Downloader::new(2).expect("client");
        let err = dl
            .download(&r, &mut go, &still)
            .await
            .expect_err("a link above the destination must be refused");
        assert!(
            matches!(err, DownloadError::LinkOrReparse(ref p) if p == &mods),
            "got {err:?}"
        );
        assert!(
            std::fs::read_dir(&outside)
                .expect("ls outside")
                .next()
                .is_none(),
            "bytes were written through the ancestor link into {}",
            outside.display()
        );
        assert!(!r.dest.exists(), "no artifact was committed");
        assert_eq!(
            server.received_requests().await.expect("count").len(),
            0,
            "the refusal happens before the body is streamed"
        );
    }

    #[test]
    fn spec_f038_a_handle_opened_on_a_reparse_point_is_rejected() {
        // The race itself (path checked, link swapped in before `open`) is
        // not determinisable in a unit test, so this asserts the half that
        // closes it: open first, then judge the *handle*. The link is already
        // sitting at the path when the handle is opened — exactly the state
        // the window would produce.
        let dir = crate::test_tempdir();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).expect("outside");
        let part = dir.path().join("k.bin.part");
        let Some(landed) = plant_link(&part, &outside) else {
            return; // host grants neither a file symlink nor a junction
        };
        // Direct assertion of the post-open rule first: a handle opened on
        // the planted path without following it is the link itself, not its
        // target. On Unix the equivalent open is refused by `O_NOFOLLOW`, so
        // the handle rule there is "must be a regular file" (asserted below).
        let mut direct = std::fs::OpenOptions::new();
        direct.read(true);
        let _ = crate::safety::guard::do_not_follow(&mut direct);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // `do_not_follow` set `FILE_FLAG_OPEN_REPARSE_POINT`; the junction
            // fallback is a DIRECTORY reparse point, and `CreateFileW` refuses
            // any directory without `FILE_FLAG_BACKUP_SEMANTICS`. Both flags
            // are passed together (a second `custom_flags` call replaces the
            // first), and a host that still refuses the open makes the test
            // skip cleanly — the repo's convention for privileged fixtures —
            // instead of panicking on the `.expect` the old version had.
            const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            if matches!(landed, Landed::Dir(_)) {
                direct.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
            }
            let Ok(handle) = direct.open(&part) else {
                return; // the host refuses this kind of open; skip, never panic
            };
            assert!(
                crate::safety::guard::handle_is_link_or_reparse(&handle),
                "the handle must be the link, not the file it points at"
            );
        }
        #[cfg(unix)]
        assert!(
            direct.open(&part).is_err(),
            "O_NOFOLLOW refuses the symlink at open time"
        );
        let err = open_part_handle(&part, false).expect_err("the opened handle is refused");
        assert!(
            matches!(err, DownloadError::LinkOrReparse(ref p) if p == &part),
            "got {err:?}"
        );
        assert_nothing_landed(&landed);
        // Unix never hands out a handle to a symlink (`O_NOFOLLOW` fails the
        // open, asserted above through the same typed refusal), so the handle
        // rule there is "must be a regular file" and is pinned directly.
        #[cfg(unix)]
        {
            let as_dir = dir.path().join("d.part");
            std::fs::create_dir(&as_dir).expect("dir");
            let handle = std::fs::File::open(&as_dir).expect("dir handle");
            assert!(
                crate::safety::guard::handle_is_link_or_reparse(&handle),
                "a directory handle must not be written through"
            );
            let plain = dir.path().join("plain.part");
            std::fs::write(&plain, b"bytes").expect("fixture");
            let handle = std::fs::File::open(&plain).expect("file handle");
            assert!(!crate::safety::guard::handle_is_link_or_reparse(&handle));
        }
    }

    #[tokio::test]
    async fn spec_f042_download_rejects_corrupt_archive() {
        let server = MockServer::start().await;
        let mut body = zip_bytes("mod.jar", b"real-zip-content");
        body.truncate(body.len() / 2);
        let digest = sha1hex(&body);
        Mock::given(method("GET"))
            .and(path("/z.jar"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
            .mount(&server)
            .await;
        let dl = Downloader::new(2).expect("client");
        let (_dir, mut r) = setup(&server, "z.jar");
        r.sha1_hex = Some(digest);
        let dest = r.dest.clone();
        assert!(matches!(
            dl.download(&r, &mut go, &still).await,
            Err(DownloadError::NotArchive)
        ));
        assert!(!dest.exists());
        assert!(!crate::safety::atomic::part_path(&dest).exists());
    }
}
