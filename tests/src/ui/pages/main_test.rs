use super::*;
use crate::plugins::repository::Index;

#[test]
fn refresh_results_for_removed_repositories_are_discarded() {
    let mut old = Sources::default();
    old.add("https://removed.example/online_repo.yaml").unwrap();
    let mut online = OnlineCatalog::new(old.clone(), Output::discard());
    let current = Sources::default();
    drop(online.refresh());
    assert!(online.update_sources(&current));
    let catalog = |sources: &Sources, time| repository::Catalog {
        indexes: sources
            .list()
            .into_iter()
            .map(|source| Index {
                source,
                plugins: Vec::new(),
                fetched_at: Some(time),
                error: None,
            })
            .collect(),
    };
    let late = catalog(&old, 1);
    for index in late.indexes.iter().cloned() {
        assert!(!online.apply(&old, Update::Index(index)));
    }
    let (retry, applied) = online.complete(old, Ok(late));
    assert!(!applied);
    assert!(retry.units() > 0);
    assert!(online.catalog.indexes.is_empty());
    let latest = catalog(&current, 2);
    for index in latest.indexes.iter().cloned() {
        assert!(online.apply(&current, Update::Index(index)));
    }
    let (_, applied) = online.complete(current, Ok(latest));
    assert!(applied);
    assert!(!online.refresh.running());
    assert_eq!(online.catalog.indexes.len(), 1);
    assert!(online.catalog.indexes[0].source.is_official());
    assert_eq!(online.catalog.indexes[0].fetched_at, Some(2));
}
