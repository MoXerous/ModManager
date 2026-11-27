//! Dynamic Modrinth tag metadata (game versions and mod loaders).
//!
//! The remote tag endpoints are the source of truth; a TTL-cached snapshot in
//! `api_cache` keeps the UI usable offline, and fixed constants are the last
//! resort. No string returned here is shown to the user directly — the UI
//! translates through i18n.

use std::cmp::Ordering;

#[cfg(test)]
mod tests;

pub const TAG_KEY: &str = "modrinth.tags.v1";
/// One day: tag lists change slowly and every production request is rated.
const CACHE_TTL_SECS: i64 = 24 * 60 * 60;
const FALLBACK_VERSIONS: [&str; 2] = ["1.21.1", "1.20.1"];
const FALLBACK_LOADERS: [&str; 2] = ["fabric", "forge"];

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MetadataSnapshot {
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub fetched_at: String,
    pub source: String,
}

impl MetadataSnapshot {
    pub fn fallback() -> Self {
        Self {
            game_versions: FALLBACK_VERSIONS.iter().map(|s| s.to_string()).collect(),
            loaders: FALLBACK_LOADERS.iter().map(|s| s.to_string()).collect(),
            fetched_at: String::new(),
            source: "fallback".to_string(),
        }
    }
}

/// Only released versions, newest first. Dotted segments are compared
/// numerically when both parse as `u32`, otherwise as strings. Snapshots and
/// pre-releases are never offered as a compatibility target.
pub fn parse_game_versions(body: &str) -> Result<Vec<String>, serde_json::Error> {
    #[derive(serde::Deserialize)]
    struct Tag {
        version: String,
        version_type: String,
    }
    let tags: Vec<Tag> = serde_json::from_str(body)?;
    let mut out: Vec<String> = tags
        .into_iter()
        .filter(|t| t.version_type == "release")
        .map(|t| t.version)
        .collect();
    out.sort_by(|a, b| compare_versions(b, a));
    Ok(out)
}

/// Ascending order for dotted versions: numeric segments compare as integers,
/// non-numeric segments as strings, and a longer prefix sorts later.
fn compare_versions(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u32>(), y.parse::<u32>()) {
                    (Ok(l), Ok(r)) => l.cmp(&r),
                    _ => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => return Ordering::Equal,
        }
    }
}

/// Only the four loaders this app can actually write into a modpack or import
/// from one, in a stable preferred order. The list originates from Modrinth's
/// loader tags, but the live endpoint also returns server platforms and other
/// names (`paper`, `bukkit`, `babric`, …) that the export and archive paths do
/// not recognise; offering them would create an instance no modpack can carry.
const SUPPORTED_LOADERS: [&str; 4] = ["fabric", "forge", "neoforge", "quilt"];

pub fn parse_loaders(body: &str) -> Result<Vec<crate::providers::LoaderTag>, serde_json::Error> {
    let tags: Vec<crate::providers::LoaderTag> = serde_json::from_str(body)?;
    let mut out: Vec<_> = tags
        .into_iter()
        .filter(|t| {
            SUPPORTED_LOADERS.contains(&t.name.as_str())
                && t.supported_project_types.iter().any(|p| p == "mod")
        })
        .collect();
    out.sort_by_key(|t| {
        SUPPORTED_LOADERS
            .iter()
            .position(|p| *p == t.name)
            .unwrap_or(SUPPORTED_LOADERS.len())
    });
    Ok(out)
}

/// Read the last cached snapshot; fall back to constants when absent, expired
/// or corrupt.
pub fn read_cached_or_fallback(db: &crate::db::Db) -> MetadataSnapshot {
    if let Ok(Some(json)) = db.cache_get(TAG_KEY, CACHE_TTL_SECS) {
        if let Ok(snap) = serde_json::from_str::<MetadataSnapshot>(&json) {
            return MetadataSnapshot {
                source: "cache".to_string(),
                ..snap
            };
        }
    }
    MetadataSnapshot::fallback()
}

/// Fetch both tag lists over the network and build a snapshot. This is the
/// async half of the seam: it takes no `Db`, so a caller can run it without
/// holding the database mutex. `None` covers transport/status/JSON errors and
/// parseable-but-empty lists — neither is a snapshot worth persisting.
pub async fn fetch_metadata(provider: &dyn crate::providers::Provider) -> Option<MetadataSnapshot> {
    let (Ok(versions), Ok(loaders)) = (
        provider.list_game_versions().await,
        provider.list_loaders().await,
    ) else {
        return None;
    };
    if versions.is_empty() || loaders.is_empty() {
        return None;
    }
    Some(MetadataSnapshot {
        game_versions: versions,
        loaders: loaders.into_iter().map(|t| t.name).collect(),
        fetched_at: chrono_like_timestamp(),
        source: "remote".to_string(),
    })
}

/// Persist a snapshot built by `fetch_metadata`. Kept synchronous and separate
/// from the fetch so callers hold the database guard only for this short write.
pub fn persist_metadata(db: &crate::db::Db, snap: &MetadataSnapshot) {
    if let Ok(json) = serde_json::to_string(snap) {
        let _ = db.cache_set(TAG_KEY, &json);
    }
}

/// Fetch from remote once, persist, and return the fresh snapshot. Any error
/// (transport, status, JSON) degrades to the cached snapshot, then constants.
/// A parseable but empty tag list is not a usable snapshot either: persisting
/// it would empty both dropdowns until the next launch, so it degrades the
/// same way and leaves any previously cached snapshot untouched.
///
/// This wrapper stays for callers that have no reason to split the seam (the
/// CLI and the core tests); the Tauri command uses `fetch_metadata` and
/// `persist_metadata` directly so no network call happens under the DB lock.
pub async fn refresh_metadata(
    db: &crate::db::Db,
    provider: &dyn crate::providers::Provider,
) -> MetadataSnapshot {
    match fetch_metadata(provider).await {
        Some(snap) => {
            persist_metadata(db, &snap);
            snap
        }
        None => read_cached_or_fallback(db),
    }
}

fn chrono_like_timestamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}
