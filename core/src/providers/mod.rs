//! Content providers: trait + Modrinth (API v2) and CurseForge (v1).
//!
//! Only provider-agnostic shapes cross the trait. CurseForge is the second
//! implementation, built from captured fixtures and keyed by ADR 0004.

pub mod curseforge;
pub mod modrinth;

pub use curseforge::{CurseForgeClient, CURSEFORGE_BASE};
pub use modrinth::{ModrinthClient, MODRINTH_BASE};

use std::collections::HashMap;
use thiserror::Error;

/// A downloadable file of a version. `url` may be empty (F-017): the file is
/// kept and the UI decides — the provider never filters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    pub filename: String,
    pub url: String,
    pub size: u64,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub slug: Option<String>,
    pub title: String,
    pub description: String,
    pub author: String,
    /// Modrinth `project_type` (`mod`, `modpack`, `shader`, …); drives
    /// loader fallbacks and overrides in `resolver`.
    pub project_type: String,
    pub categories: Vec<String>,
    pub versions: Vec<String>,
    pub downloads: u64,
    /// The catalogue's follower count (Modrinth `follows`, CurseForge
    /// `favoriteCount`). `0` when the provider reports none — a count we do
    /// not have, never an error.
    pub followers: u64,
    pub icon_url: Option<String>,
    /// Raw provider timestamp for the newest version (falling back to the
    /// project's own creation date). Never parsed here (spec §2-7).
    pub published: String,
    /// Modrinth `client_side`/`server_side` (`required`, `optional`,
    /// `unsupported`). Empty when the provider does not state them
    /// (CurseForge has no such field), so the table can say "unknown" rather
    /// than invent a side.
    pub client_side: String,
    pub server_side: String,
    /// The newest version's label (`version_number`), for the results table's
    /// Version column. `None` when the provider did not answer for it.
    pub latest_version: Option<String>,
    /// The project's own page, so a row can be opened in a browser. Derived
    /// from documented URL shapes, never guessed from an unknown field.
    pub web_url: Option<String>,
}

/// An empty record: only tests and the resolver's stub rows use it, so a new
/// column does not turn every fixture into a compile error. Production code
/// lists every field, which is what keeps the mapping honest.
impl Default for Project {
    fn default() -> Self {
        Self {
            id: String::new(),
            slug: None,
            title: String::new(),
            description: String::new(),
            author: String::new(),
            project_type: String::new(),
            categories: Vec::new(),
            versions: Vec::new(),
            downloads: 0,
            followers: 0,
            icon_url: None,
            published: String::new(),
            client_side: String::new(),
            server_side: String::new(),
            latest_version: None,
            web_url: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionDependency {
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub file_name: Option<String>,
    pub dependency_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    pub changelog: Option<String>,
    /// Raw string, never parsed (spec §2-7: no invented ISO parsing).
    pub date_published: String,
    pub version_type: String,
    /// Modrinth `status` (`listed`, `archived`, …); step 3 of the
    /// compatibility ladder (resolver §3) reads it raw.
    pub status: String,
    pub files: Vec<ProjectFile>,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub dependencies: Vec<VersionDependency>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    pub query: String,
    pub game_version: Option<String>,
    pub loader: Option<String>,
    pub project_type: String,
    pub limit: u32,
    pub offset: u32,
}

#[derive(Debug, Clone, Default)]
pub struct SearchPage {
    pub hits: Vec<Project>,
    pub total: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashAlgo {
    Sha1,
    Sha512,
}

impl HashAlgo {
    pub fn as_str(self) -> &'static str {
        match self {
            HashAlgo::Sha1 => "sha1",
            HashAlgo::Sha512 => "sha512",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LatestFilter {
    pub loaders: Vec<String>,
    pub game_versions: Vec<String>,
}

/// A Modrinth loader tag. Only provider-agnostic fields cross the trait;
/// `supported_project_types` is what keeps shaders/resources out of a mod
/// loader dropdown.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LoaderTag {
    pub name: String,
    #[serde(default)]
    pub supported_project_types: Vec<String>,
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("provider api error {status}")]
    Api { status: u16 },
    #[error("rate limited, retry in {reset_seconds}s")]
    RateLimited { reset_seconds: u64 },
    #[error("request timed out")]
    Timeout,
    #[error("transport failure")]
    Transport,
    #[error("invalid response")]
    InvalidJson,
    /// The provider has no endpoint for this capability at all. Distinct
    /// from `Ok(empty)`: "I cannot answer" is not "there is no match".
    #[error("provider does not support {capability}")]
    Unsupported { capability: &'static str },
}

#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    fn provider_id(&self) -> &'static str;
    async fn search(&self, q: &SearchQuery) -> Result<SearchPage, ProviderError>;
    async fn get_project(&self, id_or_slug: &str) -> Result<Project, ProviderError>;
    async fn get_version(&self, id: &str) -> Result<Version, ProviderError>;
    /// Fetch one version by id. Providers whose file ids are not globally
    /// unique override this; the default keeps Modrinth's one-request path.
    async fn get_version_in_project(
        &self,
        project_id: &str,
        version_id: &str,
    ) -> Result<Version, ProviderError> {
        let _ = project_id;
        self.get_version(version_id).await
    }
    async fn get_versions(
        &self,
        id_or_slug: &str,
        game_version: Option<&str>,
        loader: Option<&str>,
    ) -> Result<Vec<Version>, ProviderError>;
    /// Keys are the input hashes lowercased. `latest` selects the
    /// `/version_files/update` endpoint (F-005), else `/version_files`.
    async fn get_versions_by_hashes(
        &self,
        hashes: &[String],
        algo: HashAlgo,
        latest: Option<&LatestFilter>,
    ) -> Result<HashMap<String, Version>, ProviderError>;

    /// Modrinth tag lists. Default impl keeps non-Modrinth providers compiling.
    async fn list_game_versions(&self) -> Result<Vec<String>, ProviderError> {
        Ok(Vec::new())
    }
    async fn list_loaders(&self) -> Result<Vec<LoaderTag>, ProviderError> {
        Ok(Vec::new())
    }
}
