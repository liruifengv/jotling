use std::cmp::Ordering;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use futures::AsyncReadExt as _;
use gpui_kit::http_client::{AsyncBody, HttpClient};

pub const RELEASES_ATOM_URL: &str = "https://github.com/liruifengv/jotling/releases.atom";
pub const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;
const MAX_FEED_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub url: String,
}

fn parse_version(raw: &str) -> Option<(String, Vec<u64>, bool)> {
    let version = raw.trim().trim_start_matches(['v', 'V']);
    let (core, is_prerelease) = match version.split_once('-') {
        Some((c, pre)) => (c, !pre.is_empty()),
        None => (version, false),
    };
    let core = core.split('+').next().unwrap_or(core);
    if core.is_empty() {
        return None;
    }
    let mut numbers = Vec::new();
    for part in core.split('.') {
        numbers.push(part.parse::<u64>().ok()?);
    }
    Some((version.to_string(), numbers, is_prerelease))
}

pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let (_, mut a_nums, _) = parse_version(a)?;
    let (_, mut b_nums, _) = parse_version(b)?;
    let len = a_nums.len().max(b_nums.len());
    a_nums.resize(len, 0);
    b_nums.resize(len, 0);
    Some(a_nums.cmp(&b_nums))
}

pub fn is_newer_stable(candidate: &str, current: &str) -> bool {
    let Some((_, _, is_prerelease)) = parse_version(candidate) else {
        return false;
    };
    if is_prerelease {
        return false;
    }
    compare_versions(candidate, current) == Some(Ordering::Greater)
}

fn extract_tag_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim())
}

pub fn parse_latest_stable_release(xml: &str) -> Option<ReleaseInfo> {
    let mut rest = xml;
    while let Some(entry_start) = rest.find("<entry>") {
        rest = &rest[entry_start + "<entry>".len()..];
        let entry_end = rest.find("</entry>").unwrap_or(rest.len());
        let entry = &rest[..entry_end];
        rest = &rest[entry_end..];

        let Some(title) = extract_tag_text(entry, "title") else {
            continue;
        };
        let Some((version, _, is_prerelease)) = parse_version(title) else {
            continue;
        };
        if is_prerelease {
            continue;
        }

        let url = entry
            .split("<link")
            .skip(1)
            .filter_map(|seg| seg.split('>').next())
            .filter(|attrs| {
                let mut alternate = false;
                for attr in attrs.split_whitespace() {
                    if let Some(val) = attr.strip_prefix("rel=") {
                        alternate = val.trim_matches(['"', '\'']) == "alternate";
                    }
                }
                alternate || !attrs.contains("rel=")
            })
            .find_map(|attrs| {
                let href_pos = attrs.find("href=")? + 5;
                let tail = attrs[href_pos..].trim_start();
                let quote = tail.chars().next()?;
                if quote != '"' && quote != '\'' {
                    return None;
                }
                let end = tail[1..].find(quote)? + 1;
                Some(tail[1..end].replace("&amp;", "&"))
            })
            .unwrap_or_else(|| {
                format!("https://github.com/liruifengv/jotling/releases/tag/v{version}")
            });

        return Some(ReleaseInfo { version, url });
    }
    None
}

pub fn should_check_now(last_check_at: i64, now: i64) -> bool {
    last_check_at <= 0
        || now < last_check_at
        || now.saturating_sub(last_check_at) >= CHECK_INTERVAL_SECS
}

pub async fn fetch_latest_stable_release(client: Arc<dyn HttpClient>) -> Result<ReleaseInfo> {
    let response = client
        .get(RELEASES_ATOM_URL, AsyncBody::empty(), true)
        .await
        .context("requesting releases feed")?;
    if !response.status().is_success() {
        bail!("releases feed returned HTTP {}", response.status());
    }
    let body = response.into_body();
    let mut bytes = Vec::new();
    body.take(MAX_FEED_BYTES + 1)
        .read_to_end(&mut bytes)
        .await
        .context("reading releases feed")?;
    if bytes.len() as u64 > MAX_FEED_BYTES {
        bail!("releases feed exceeds size limit");
    }
    let xml = String::from_utf8(bytes).context("releases feed is not valid UTF-8")?;
    parse_latest_stable_release(&xml).context("no stable release found in feed")
}
