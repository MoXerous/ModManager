//! Dynamic Modrinth tag metadata bridge.
//!
//! The webview asks for one snapshot; fetching, caching and fallback all live
//! in `mm-core`. `refresh_metadata` is called once at startup, and the UI
//! reads the persisted result through `get_metadata` afterwards.

use mm_core::db::Db;
use mm_core::providers::Provider;

use crate::dto::{IpcError, MetadataDto};
use crate::state::AppState;

/// Reads the last cached snapshot, or the offline fallback. Never touches the
/// network, so it can answer even when Modrinth is down.
pub(crate) fn get_metadata_at(db: &Db) -> MetadataDto {
    to_dto(mm_core::metadata::read_cached_or_fallback(db))
}

#[tauri::command]
pub async fn get_metadata(state: tauri::State<'_, AppState>) -> Result<MetadataDto, IpcError> {
    state.with_db(|db| Ok(get_metadata_at(db))).await
}

/// Called ONCE at app startup: fetch the tag lists from Modrinth and persist
/// them to `api_cache`. The selector is Modrinth-only: the other providers'
/// default tag methods return empty vectors, which would overwrite a good
/// snapshot with empty lists.
#[tauri::command]
pub async fn refresh_metadata(state: tauri::State<'_, AppState>) -> Result<MetadataDto, IpcError> {
    let provider =
        crate::providers::build(state.inner(), mm_core::providers::modrinth::PROVIDER_ID)?;
    refresh_with_provider(state.inner(), provider).await
}

/// The body of `refresh_metadata`, with the provider injected so the bridge can
/// be exercised against wiremock.
///
/// The two halves are deliberately separated: `fetch_metadata` awaits both
/// HTTP calls with **no database guard held**, then `with_db` takes the guard
/// only for the short cache read/write. Holding the mutex across the fetch
/// would stall every other DB-backed command for the whole network timeout.
pub(crate) async fn refresh_with_provider(
    state: &AppState,
    provider: Box<dyn Provider>,
) -> Result<MetadataDto, IpcError> {
    let fetched = mm_core::metadata::fetch_metadata(provider.as_ref()).await;
    state
        .with_db(move |db| match fetched {
            Some(snap) => {
                mm_core::metadata::persist_metadata(db, &snap);
                Ok(to_dto(snap))
            }
            None => Ok(get_metadata_at(db)),
        })
        .await
}

fn to_dto(snap: mm_core::metadata::MetadataSnapshot) -> MetadataDto {
    MetadataDto {
        game_versions: snap.game_versions,
        loaders: snap.loaders,
        fetched_at: snap.fetched_at,
        source: snap.source,
    }
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    fn state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = mm_core::db::open(&dir.path().join("t.db")).expect("db");
        (dir, AppState::from_db(db))
    }

    /// The wire shape is the one the frontend store reads: camelCase, with
    /// `source` carried as data rather than a translated sentence.
    #[test]
    fn spec_metadata_dto_uses_the_camel_case_wire_shape() {
        let dto = to_dto(mm_core::metadata::MetadataSnapshot {
            game_versions: vec!["1.21.1".to_string()],
            loaders: vec!["fabric".to_string()],
            fetched_at: "123".to_string(),
            source: "remote".to_string(),
        });
        let json = serde_json::to_value(&dto).expect("serialize the metadata DTO");
        assert_eq!(json["gameVersions"][0], "1.21.1");
        assert_eq!(json["loaders"][0], "fabric");
        assert_eq!(json["fetchedAt"], "123");
        assert_eq!(json["source"], "remote");
        assert!(json.get("game_versions").is_none(), "snake_case leaked");
    }

    /// `get_metadata` answers from the persisted cache without any provider:
    /// the cache row is the same one `refresh_metadata` writes.
    #[test]
    fn spec_metadata_get_reads_the_cached_snapshot() {
        let (_dir, state) = state();
        let snapshot = mm_core::metadata::MetadataSnapshot {
            game_versions: vec!["1.20.1".to_string()],
            loaders: vec!["forge".to_string()],
            fetched_at: "42".to_string(),
            source: "remote".to_string(),
        };
        let body = serde_json::to_string(&snapshot).expect("snapshot json");
        tauri::async_runtime::block_on(state.with_db(move |db| {
            db.cache_set(mm_core::metadata::TAG_KEY, &body)
                .map_err(IpcError::internal)
        }))
        .expect("write the cached snapshot");

        let dto = tauri::async_runtime::block_on(get_metadata_at_test(&state))
            .expect("a cached snapshot is data, not an error");
        assert_eq!(dto.source, "cache");
        assert_eq!(dto.game_versions, vec!["1.20.1".to_string()]);
        assert_eq!(dto.loaders, vec!["forge".to_string()]);
    }

    async fn get_metadata_at_test(state: &AppState) -> Result<MetadataDto, IpcError> {
        state.with_db(|db| Ok(get_metadata_at(db))).await
    }

    async fn server_with(bodies: [(&str, u16, &str); 2], expected: u64) -> MockServer {
        let server = MockServer::start().await;
        for (tag_path, status, body) in bodies {
            Mock::given(method("GET"))
                .and(path(tag_path))
                .respond_with(ResponseTemplate::new(status).set_body_string(body))
                .expect(expected)
                .mount(&server)
                .await;
        }
        server
    }

    fn client_for(server: &MockServer) -> Box<dyn Provider> {
        Box::new(
            mm_core::providers::ModrinthClient::with_base(&server.uri())
                .expect("a loopback client"),
        )
    }

    /// One startup refresh fetches both tag lists and leaves a snapshot the
    /// read command can serve afterwards. The endpoints are wiremock, so no
    /// test reaches the real Modrinth API.
    #[test]
    fn spec_metadata_refresh_fetches_once_and_persists_the_snapshot() {
        tauri::async_runtime::block_on(async {
            let server = server_with(
                [
                    (
                        "/tag/game_version",
                        200,
                        r#"[{"version":"1.20.1","version_type":"release"},
                         {"version":"1.21.1","version_type":"release"},
                         {"version":"1.21.1-rc1","version_type":"snapshot"}]"#,
                    ),
                    (
                        "/tag/loader",
                        200,
                        r#"[{"name":"forge","supported_project_types":["mod"]},
                         {"name":"fabric","supported_project_types":["mod"]},
                         {"name":"iris","supported_project_types":["shader"]}]"#,
                    ),
                ],
                1,
            )
            .await;

            let (_dir, state) = state();
            let fresh = refresh_with_provider(&state, client_for(&server))
                .await
                .expect("refresh");

            assert_eq!(fresh.source, "remote");
            assert_eq!(fresh.game_versions, vec!["1.21.1", "1.20.1"]);
            assert_eq!(fresh.loaders, vec!["fabric", "forge"]);
            assert!(!fresh.fetched_at.is_empty(), "no fetch timestamp");

            // The next read serves the persisted snapshot, not the constants.
            let cached = get_metadata_at_test(&state).await.expect("cached read");
            assert_eq!(cached.source, "cache");
            assert_eq!(cached.game_versions, fresh.game_versions);
            assert_eq!(cached.loaders, fresh.loaders);
        });
    }

    /// A parseable but empty list is not a snapshot: the old cache row must
    /// survive byte-for-byte, and the answer is relabelled `cache`.
    #[test]
    fn spec_metadata_refresh_with_empty_tags_keeps_the_previous_cache() {
        tauri::async_runtime::block_on(async {
            let server = server_with(
                [("/tag/game_version", 200, "[]"), ("/tag/loader", 200, "[]")],
                1,
            )
            .await;
            let (_dir, state) = state();
            let cached = mm_core::metadata::MetadataSnapshot {
                game_versions: vec!["1.20.1".to_string()],
                loaders: vec!["forge".to_string()],
                fetched_at: "7".to_string(),
                source: "remote".to_string(),
            };
            let body = serde_json::to_string(&cached).expect("json");
            let seed = body.clone();
            state
                .with_db(move |db| {
                    db.cache_set(mm_core::metadata::TAG_KEY, &seed)
                        .map_err(IpcError::internal)
                })
                .await
                .expect("seed the cache");

            let answer = refresh_with_provider(&state, client_for(&server))
                .await
                .expect("refresh");
            assert_eq!(answer.source, "cache");
            assert_eq!(answer.game_versions, cached.game_versions);
            assert_eq!(answer.loaders, cached.loaders);

            let stored = state
                .with_db(|db| {
                    Ok(db
                        .cache_get(mm_core::metadata::TAG_KEY, 86400)
                        .map_err(IpcError::internal)?
                        .unwrap_or_default())
                })
                .await
                .expect("read the raw cache row");
            assert_eq!(stored, body, "an empty fetch must not rewrite the cache");
        });
    }

    /// A corrupt row cannot be parsed, and a failed fetch cannot replace it:
    /// the answer is the fixed fallback, never a half-built snapshot.
    #[test]
    fn spec_metadata_refresh_with_corrupt_cache_falls_back() {
        tauri::async_runtime::block_on(async {
            // The provider retries once on a server error, so two hits each.
            let server = server_with(
                [
                    ("/tag/game_version", 500, "unavailable"),
                    ("/tag/loader", 500, "unavailable"),
                ],
                2,
            )
            .await;
            let (_dir, state) = state();
            state
                .with_db(|db| {
                    db.cache_set(mm_core::metadata::TAG_KEY, "{not json")
                        .map_err(IpcError::internal)
                })
                .await
                .expect("seed a corrupt cache row");

            let answer = refresh_with_provider(&state, client_for(&server))
                .await
                .expect("refresh");
            assert_eq!(answer.source, "fallback");
            assert!(answer.game_versions.contains(&"1.21.1".to_string()));
            assert!(answer.loaders.contains(&"fabric".to_string()));
        });
    }
}
