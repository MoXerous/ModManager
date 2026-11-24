use super::{parse_game_versions, parse_loaders, MetadataSnapshot, TAG_KEY};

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
    let body = r#"[{"name":"neoforge","supported_project_types":["mod"]},
                   {"name":"fabric","supported_project_types":["mod"]},
                   {"name":"iris","supported_project_types":["shader"]}]"#;
    let got = parse_loaders(body).expect("parse");
    assert_eq!(got[0].name, "fabric");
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
