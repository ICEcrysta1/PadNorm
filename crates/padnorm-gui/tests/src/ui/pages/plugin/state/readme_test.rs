use padnorm_core::integrations::output::Output;
use padnorm_platform::wait::Wake;

use super::*;

#[test]
fn refreshing_the_repository_retries_only_failed_or_pending_readmes() {
    let (commands, _) = std::sync::mpsc::channel();
    let mut page = Page::new(commands, Wake::new().unwrap(), Output::new(|_| {}));
    let release = Release {
        id: "demo".into(),
        guid: "75aceb2e-0a46-45f6-8746-9ce73550e27f".into(),
        version: "1.0.0".into(),
        download_url: "https://example.org/manifest.yaml".into(),
    };
    page.selected = Some(Selection::Online {
        source: "repo".into(),
        guid: release.guid.clone(),
        id: release.id.clone(),
    });
    let failed = Box::new(Document {
        request: Readme {
            source: Source::Online {
                repository: "repo".into(),
                release,
            },
            path: "README.md".into(),
        },
        generation: page.readme_generation,
        body: Err("offline".into()),
    });
    page.apply_readme(failed.clone());
    page.refresh_readme("other");
    assert!(page.document.as_ref().unwrap().body.is_err());
    assert_eq!(page.readme_generation, failed.generation);
    page.refresh_readme("repo");
    assert!(page.document.is_none());
    let success = Box::new(Document {
        generation: page.readme_generation,
        body: Ok(Vec::new()),
        request: failed.request.clone(),
    });
    page.apply_readme(success);
    page.apply_readme(failed);
    assert!(page.document.as_ref().unwrap().body.is_ok());
    page.refresh_readme("repo");
    assert!(page.document.as_ref().unwrap().body.is_ok());
}
