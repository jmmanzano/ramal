//! Local, independently signed observations of the effective enterprise policy.
//! The audit key is deliberately separate from the policy-signing key.
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::{
    digest,
    rand::SystemRandom,
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const MAX_JOURNAL: u64 = 256 * 1024 * 1024;
const HEADER: &[u8] = br#"{"alg":"EdDSA","typ":"JWT"}"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    state: String,
    policy_hash: Option<String>,
    configuration: Option<String>,
    document: Option<String>,
    email: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    iss: String,
    iat: i64,
    utc: String,
    sequence: u64,
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    user_email: Option<String>,
    previous_sha256: Option<String>,
    event: String,
    state: String,
    policy_sha256: Option<String>,
    configuration_json: Option<String>,
    policy_document: Option<String>,
    ramal_version: String,
}

#[derive(Serialize)]
struct Export {
    format: &'static str,
    version: u32,
    public_key: String,
    records: Vec<String>,
}

fn hash(bytes: &[u8]) -> String {
    digest::digest(&digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn session_id() -> Result<String, String> {
    static SESSION: OnceLock<Result<String, String>> = OnceLock::new();
    SESSION
        .get_or_init(|| {
            let mut bytes = [0u8; 16];
            ring::rand::SecureRandom::fill(&SystemRandom::new(), &mut bytes)
                .map_err(|_| "Could not create an audit session identifier.".to_owned())?;
            Ok(B64.encode(bytes))
        })
        .clone()
}

fn directory() -> Result<PathBuf, String> {
    eframe::storage_dir("ramal")
        .map(|p| p.join("enterprise-audit"))
        .ok_or_else(|| "Could not find the application data directory.".into())
}

fn ensure_directory(dir: &Path) -> Result<(), String> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir).map_err(|e| e.to_string())?;
    let meta = std::fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
    if !meta.is_dir() {
        return Err("Invalid audit directory.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 {
            return Err("The audit directory must be private.".into());
        }
    }
    Ok(())
}

fn private_file(path: &Path, append: bool, create_new: bool) -> Result<std::fs::File, String> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true)
        .write(true)
        .append(append)
        .create_new(create_new);
    if !create_new {
        opts.create(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if !meta.is_file() {
            return Err("Invalid audit file.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.mode() & 0o077 != 0 {
                return Err("The audit file must be private.".into());
            }
        }
    }
    opts.open(path).map_err(|e| e.to_string())
}

fn key_pair(dir: &Path, journal_empty: bool) -> Result<Ed25519KeyPair, String> {
    let path = dir.join("signing-key.pk8");
    if !path.try_exists().map_err(|e| e.to_string())? {
        if !journal_empty {
            return Err("The audit signing key is missing.".into());
        }
        let bytes = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| "Could not generate the audit signing key.")?;
        let mut file = private_file(&path, false, true)?;
        file.write_all(bytes.as_ref())
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
    }
    let mut bytes = Vec::new();
    private_file(&path, false, false)?
        .take(1025)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1024 {
        return Err("Invalid audit signing key.".into());
    }
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| "Invalid audit signing key.".into())
}

fn verify_records(records: &[String], public: &[u8]) -> Result<Option<Entry>, String> {
    let mut previous = None;
    let mut last: Option<Entry> = None;
    for (index, token) in records.iter().enumerate() {
        let parts: Vec<_> = token.split('.').collect();
        if parts.len() != 3 || B64.decode(parts[0]).map_err(|_| "Invalid audit header.")? != HEADER
        {
            return Err("Invalid audit header.".into());
        }
        let sig = B64
            .decode(parts[2])
            .map_err(|_| "Invalid audit signature.")?;
        let input = format!("{}.{}", parts[0], parts[1]);
        UnparsedPublicKey::new(&ED25519, public)
            .verify(input.as_bytes(), &sig)
            .map_err(|_| "Invalid audit signature.")?;
        let bytes = B64.decode(parts[1]).map_err(|_| "Invalid audit record.")?;
        let entry: Entry = serde_json::from_slice(&bytes).map_err(|_| "Invalid audit record.")?;
        if entry.iss != "ramal-local-audit"
            || entry.sequence != index as u64
            || entry.previous_sha256 != previous
            || last.as_ref().is_some_and(|p| entry.iat < p.iat)
        {
            return Err("The audit chain is incomplete or the clock moved backwards.".into());
        }
        if let Some(config) = &entry.configuration_json {
            serde_json::from_str::<serde_json::Value>(config)
                .map_err(|_| "Invalid audit configuration.")?;
        }
        if let Some(document) = &entry.policy_document
            && entry.policy_sha256.as_ref() != Some(&hash(document.as_bytes()))
        {
            return Err("Invalid audit policy hash.".into());
        }
        previous = Some(hash(token.as_bytes()));
        last = Some(entry);
    }
    Ok(last)
}

fn signed_entry(entry: &Entry, key: &Ed25519KeyPair) -> Result<String, String> {
    let payload = serde_json::to_vec(entry).map_err(|e| e.to_string())?;
    let input = format!("{}.{}", B64.encode(HEADER), B64.encode(payload));
    let signature = key.sign(input.as_bytes());
    Ok(format!("{input}.{}", B64.encode(signature.as_ref())))
}

fn append_and_maybe_export(
    dir: &Path,
    snapshot: Snapshot,
    event: &str,
    now: OffsetDateTime,
    output: Option<&Path>,
) -> Result<(), String> {
    let journal = dir.join("records.jwtl");
    if snapshot.state == "personal" && !journal.try_exists().map_err(|e| e.to_string())? {
        return Err("No enterprise audit has been recorded yet.".into());
    }
    ensure_directory(&dir)?;
    let mut file = private_file(&journal, true, false)?;
    file.lock().map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    if size > MAX_JOURNAL {
        return Err("The local audit journal exceeds its supported size.".into());
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut text = String::new();
    (&mut file)
        .take(MAX_JOURNAL + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > MAX_JOURNAL || (!text.is_empty() && !text.ends_with('\n')) {
        return Err("The local audit journal is incomplete.".into());
    }
    let mut records: Vec<String> = text.lines().map(str::to_owned).collect();
    let key = key_pair(dir, records.is_empty())?;
    let last = verify_records(&records, key.public_key().as_ref())?;
    let iat = now.unix_timestamp();
    if last.as_ref().is_some_and(|p| iat < p.iat) {
        return Err("The system clock moved backwards. Audit recording was stopped.".into());
    }
    let changed = last.as_ref().is_none_or(|p| {
        p.state != snapshot.state
            || p.policy_sha256 != snapshot.policy_hash
            || p.user_email != snapshot.email
    });
    let entry = Entry {
        iss: "ramal-local-audit".into(),
        iat,
        utc: now.format(&Rfc3339).map_err(|e| e.to_string())?,
        sequence: records.len() as u64,
        session_id: session_id()?,
        user_email: snapshot.email,
        previous_sha256: records.last().map(|s| hash(s.as_bytes())),
        event: event.into(),
        state: snapshot.state,
        policy_sha256: snapshot.policy_hash,
        configuration_json: if changed {
            snapshot.configuration
        } else {
            None
        },
        policy_document: if changed { snapshot.document } else { None },
        ramal_version: env!("CARGO_PKG_VERSION").into(),
    };
    let token = signed_entry(&entry, &key)?;
    writeln!(file, "{token}")
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    records.push(token);
    if let Some(path) = output {
        let export = Export {
            format: "ramal-audit",
            version: 1,
            public_key: B64.encode(key.public_key().as_ref()),
            records,
        };
        let bytes = serde_json::to_vec_pretty(&export).map_err(|e| e.to_string())?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut dest = options
            .open(path)
            .map_err(|e| format!("Could not create the audit export: {e}"))?;
        dest.write_all(&bytes)
            .and_then(|_| dest.sync_all())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn snapshot() -> Result<Snapshot, String> {
    let (state, source, configuration, email) = crate::enterprise::audit_snapshot()?;
    let policy_hash = source.as_deref().map(hash);
    let document = source
        .map(String::from_utf8)
        .transpose()
        .map_err(|e| e.to_string())?;
    Ok(Snapshot {
        state,
        policy_hash,
        configuration,
        document,
        email,
    })
}

enum Job {
    Record(Snapshot, &'static str, OffsetDateTime, egui::Context),
    Export(Snapshot, PathBuf, OffsetDateTime, egui::Context),
    Flush(mpsc::Sender<()>),
}

static WORKER: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
static STATUS: Mutex<Option<Result<String, String>>> = Mutex::new(None);

fn submit(job: Job) {
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for job in rx {
                let (result, ctx, exported) = match job {
                    Job::Record(s, event, now, ctx) => {
                        if s.state == "personal"
                            && directory()
                                .ok()
                                .is_some_and(|d| !d.join("records.jwtl").exists())
                        {
                            continue;
                        }
                        let result = directory()
                            .and_then(|dir| append_and_maybe_export(&dir, s, event, now, None));
                        (result, ctx, false)
                    }
                    Job::Export(s, path, now, ctx) => {
                        let result = directory().and_then(|dir| {
                            append_and_maybe_export(&dir, s, "export", now, Some(&path))
                        });
                        (result, ctx, true)
                    }
                    Job::Flush(done) => {
                        let _ = done.send(());
                        continue;
                    }
                };
                if let Ok(mut status) = STATUS.lock() {
                    *status = Some(result.map(|_| {
                        if exported {
                            "Audit export saved.".into()
                        } else {
                            "Local audit updated.".into()
                        }
                    }));
                }
                ctx.request_repaint();
            }
        });
        tx
    });
    if worker.send(job).is_err()
        && let Ok(mut status) = STATUS.lock()
    {
        *status = Some(Err("The local audit worker stopped.".into()));
    }
}

/// Called whenever Ramal loads or changes the effective policy.
pub(crate) fn applied(ctx: &egui::Context) {
    match snapshot() {
        Ok(s) => {
            let first = ctx
                .data(|d| d.get_temp::<Snapshot>(egui::Id::new("enterprise-audit-snapshot")))
                .is_none();
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("enterprise-audit-snapshot"), s.clone()));
            let event = match s.state.as_str() {
                _ if first => "session_opened",
                "managed" => "policy_applied",
                "blocked" => "policy_blocked",
                _ => "policy_removed",
            };
            submit(Job::Record(
                s,
                event,
                OffsetDateTime::now_utc(),
                ctx.clone(),
            ));
        }
        Err(error) => {
            if let Ok(mut status) = STATUS.lock() {
                *status = Some(Err(error));
            }
        }
    }
}

pub(crate) fn closed(ctx: &egui::Context) {
    if let Some(s) =
        ctx.data(|d| d.get_temp::<Snapshot>(egui::Id::new("enterprise-audit-snapshot")))
        && s.state == "managed"
    {
        submit(Job::Record(
            s,
            "session_closed",
            OffsetDateTime::now_utc(),
            ctx.clone(),
        ));
    }
}

/// Records that Ramal committed with a personal identity in a company repository.
pub(crate) fn personal_commit(ctx: &egui::Context) {
    if let Some(s) =
        ctx.data(|d| d.get_temp::<Snapshot>(egui::Id::new("enterprise-audit-snapshot")))
        && s.state == "managed"
    {
        submit(Job::Record(
            s,
            "personal_identity_commit",
            OffsetDateTime::now_utc(),
            ctx.clone(),
        ));
    }
}

pub(crate) fn export(ctx: &egui::Context, path: PathBuf) {
    if let Some(s) =
        ctx.data(|d| d.get_temp::<Snapshot>(egui::Id::new("enterprise-audit-snapshot")))
    {
        submit(Job::Export(s, path, OffsetDateTime::now_utc(), ctx.clone()));
    }
}

pub(crate) fn status() -> Option<Result<String, String>> {
    STATUS.lock().ok().and_then(|s| s.clone())
}

pub(crate) fn public_key() -> Result<String, String> {
    let dir = directory()?;
    let key = key_pair(&dir, false)?;
    Ok(B64.encode(key.public_key().as_ref()))
}

pub(crate) fn flush() {
    if let Some(worker) = WORKER.get() {
        let (tx, rx) = mpsc::channel();
        if worker.send(Job::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_journal_exports_and_detects_tampering() -> Result<(), Box<dyn std::error::Error>> {
        let rng = SystemRandom::new();
        let mut random = [0u8; 16];
        ring::rand::SecureRandom::fill(&rng, &mut random).map_err(|_| "random")?;
        let dir = std::env::temp_dir().join(format!("ramal-audit-test-{}", B64.encode(random)));
        let journal = dir.join("records.jwtl");
        let output = dir.join("export.raudit");
        let document = r#"{"version":1,"companies":[]}"#;
        let snap = || Snapshot {
            state: "managed".into(),
            policy_hash: Some(hash(document.as_bytes())),
            configuration: Some(document.into()),
            document: Some(document.into()),
            email: None,
        };
        let now = OffsetDateTime::now_utc();
        append_and_maybe_export(&dir, snap(), "policy_applied", now, None)?;
        append_and_maybe_export(&dir, snap(), "export", now, Some(&output))?;
        let bundle: serde_json::Value = serde_json::from_slice(&std::fs::read(output)?)?;
        let key = B64.decode(bundle["public_key"].as_str().ok_or("public key")?)?;
        let mut records: Vec<String> = serde_json::from_value(bundle["records"].clone())?;
        assert_eq!(records.len(), 2);
        assert!(verify_records(&records, &key)?.is_some());
        records[0].push('x');
        assert!(verify_records(&records, &key).is_err());
        assert!(std::fs::metadata(journal)?.len() > 0);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
