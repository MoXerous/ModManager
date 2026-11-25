use super::{parse_game_versions, parse_loaders, refresh_metadata, MetadataSnapshot, TAG_KEY};
use crate::db::open as open_db;
use crate::providers::ModrinthClient;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[test]
fn spec_metadata_release_versions_only_and_sorted() {
    let body = r#"[{"version":"1.21.1","version_type":"release"},
                   {"version":"1.21.1-rc1","version_type":"snapshot"},
                   {"version":"1.20.1","version_type":"release"},
                   {"version":"1.9","version_type":"release"}]"#;
    let got = parse_game_versions(body).expect("parse");
    assert_eq!(got, vec!["1.21.1", "1.20.1", "1.9"]);
}

#[test]
fn spec_metadata_loaders_keep_name_and_project_types() {
    // "paper" is a real Modrinth loader tag with project type "mod", but the
    // app cannot write or import it — it must never reach a dropdown.
    let body = r#"[{"name":"neoforge","supported_project_types":["mod"]},
                   {"name":"paper","supported_project_types":["mod"]},
                   {"name":"fabric","supported_project_types":["mod"]},
                   {"name":"iris","supported_project_types":["shader"]}]"#;
    let got = parse_loaders(body).expect("parse");
    assert_eq!(
        got.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        vec!["fabric", "neoforge"]
    );
    assert!(!got.iter().any(|l| l.name == "paper"));
    assert!(got
        .iter()
        .all(|l| l.supported_project_types.iter().any(|p| p == "mod")));
}

#[test]
fn spec_metadata_snapshot_falls_back_to_constants_when_cache_empty() {
    let snap = MetadataSnapshot::fallback();
    assert_eq!(snap.source, "fallback");
    assert!(snap.game_versions.contains(&"1.21.1".to_string()));
    assert!(snap.loaders.contains(&"fabric".to_string()));
    assert_eq!(TAG_KEY, "modrinth.tags.v1");
}

#[tokio::test]
async fn spec_metadata_empty_remote_tags_fall_back_without_persisting() {
    let server = MockServer::start().await;
    for tag_path in ["/tag/game_version", "/tag/loader"] {
        Mock::given(method("GET"))
            .and(path(tag_path))
            .respond_with(ResponseTemplate::new(200).set_body_string("[]"))
            .mount(&server)
            .await;
    }

    let dir = crate::test_tempdir();
    let db = open_db(&dir.path().join("metadata.sqlite")).expect("db");
    let client = ModrinthClient::with_base(&server.uri()).expect("client");

    let snap = refresh_metadata(&db, &client).await;
    assert_eq!(snap.source, "fallback");
    assert!(
        !snap.game_versions.is_empty(),
        "fallback versions must survive"
    );
    assert!(!snap.loaders.is_empty(), "fallback loaders must survive");
    assert_eq!(
        db.cache_get(TAG_KEY, 86400).expect("cache"),
        None,
        "an empty remote snapshot must never be persisted"
    );

    // A previous good snapshot stays usable and is relabelled as `cache`.
    let cached = MetadataSnapshot {
        game_versions: vec!["1.20.1".to_string()],
        loaders: vec!["fabric".to_string()],
        fetched_at: "1".to_string(),
        source: "remote".to_string(),
    };
    db.cache_set(TAG_KEY, &serde_json::to_string(&cached).expect("json"))
        .expect("set cache");
    let again = refresh_metadata(&db, &client).await;
    assert_eq!(again.source, "cache");
    assert_eq!(again.game_versions, cached.game_versions);
    assert_eq!(again.loaders, cached.loaders);
}
