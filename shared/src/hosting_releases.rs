use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

#[derive(Clone, Serialize)]
pub struct HostingRelease {
    pub component: String,
    pub tag: String,
    pub version: semver::Version,
    pub image: String,
    pub url: String,
}

pub fn build_version() -> Option<&'static str> {
    let value = option_env!("OUTBACK_BUILD_VERSION")?;
    let parsed = semver::Version::parse(value).ok()?;
    (parsed.pre.is_empty() && parsed.build.is_empty()).then_some(value)
}

pub fn repository() -> Option<String> {
    let value = std::env::var("OUTBACK_RELEASE_REPOSITORY")
        .unwrap_or_else(|_| "sootypage/outbackserver-hosting-panel".to_owned())
        .trim()
        .to_ascii_lowercase();
    let (owner, repo) = value.split_once('/')?;
    fn slug(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 100
            && value.as_bytes()[0].is_ascii_alphanumeric()
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    }
    (slug(owner) && slug(repo)).then_some(value)
}

pub fn runner_token_matches(target: &str, supplied: &str) -> bool {
    supplied.len() >= 32
        && runner_token(target).is_some_and(|secret| {
            constant_time_eq::constant_time_eq(secret.as_bytes(), supplied.as_bytes())
        })
}

pub fn runner_token(target: &str) -> Option<String> {
    std::env::var("OUTBACK_UPDATER_TOKENS")
        .ok()?
        .split(',')
        .find_map(|entry| {
            let (key, secret) = entry.trim().split_once('=')?;
            (key == target
                && (32..=128).contains(&secret.len())
                && secret
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte)))
            .then(|| secret.to_owned())
        })
}

type ReleasesCache = Option<(Instant, BTreeMap<String, HostingRelease>)>;
static CACHE: LazyLock<Mutex<ReleasesCache>> = LazyLock::new(|| Mutex::new(None));

pub async fn latest(
    state: &crate::State,
    force: bool,
) -> anyhow::Result<BTreeMap<String, HostingRelease>> {
    let Some(repo) = repository() else {
        return Ok(BTreeMap::new());
    };
    let mut cache = CACHE.lock().await;
    if !force
        && let Some((when, releases)) = &*cache
        && when.elapsed() < Duration::from_mins(5)
    {
        return Ok(releases.clone());
    }

    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        draft: bool,
        prerelease: bool,
        body: Option<String>,
    }

    let list = state
        .client
        .get(format!(
            "https://api.github.com/repos/{repo}/releases?per_page=100"
        ))
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(12))
        .send()
        .await?
        .error_for_status()?
        .json::<Vec<Release>>()
        .await?;
    let mut releases = BTreeMap::<String, HostingRelease>::new();
    for release in list
        .into_iter()
        .filter(|item| !item.draft && !item.prerelease)
    {
        for component in ["panel", "wings", "db-agent"] {
            let Some(version) = release
                .tag_name
                .strip_prefix(&format!("{component}-v"))
                .and_then(|version| semver::Version::parse(version).ok())
                .filter(|version| version.pre.is_empty())
            else {
                continue;
            };
            if releases
                .get(component)
                .is_some_and(|current| current.version >= version)
            {
                continue;
            }
            let image_prefix = format!("ghcr.io/{repo}-{component}@sha256:");
            let image = release
                .body
                .as_deref()
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .find(|line| {
                    line.strip_prefix(&image_prefix).is_some_and(|digest| {
                        digest.len() == 64
                            && digest
                                .bytes()
                                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                    })
                });
            let Some(image) = image else { continue };
            releases.insert(
                component.to_owned(),
                HostingRelease {
                    component: component.to_owned(),
                    url: format!(
                        "https://github.com/{repo}/releases/tag/{}",
                        release.tag_name
                    ),
                    tag: release.tag_name.clone(),
                    version,
                    image: image.to_owned(),
                },
            );
        }
    }
    *cache = Some((Instant::now(), releases.clone()));
    Ok(releases)
}
