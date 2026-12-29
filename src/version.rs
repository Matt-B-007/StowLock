// SPDX-License-Identifier: GPL-3.0-or-later
//! Version tags: stable/beta suggestions and validation (semver).

use semver::{Prerelease, Version};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Beta,
}

impl Channel {
    pub fn label(&self) -> &'static str {
        match self {
            Channel::Stable => "STABLE",
            Channel::Beta => "BETA",
        }
    }
    pub fn key(&self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        }
    }
}

pub fn parse_tag(tag: &str, prefix: &str) -> Option<Version> {
    let t = tag.trim();
    let t = t.strip_prefix(prefix).unwrap_or(t);
    let t = t.strip_prefix('v').unwrap_or(t);
    Version::parse(t).ok()
}

/// A version read from any tag, whatever comes before its first digit
/// ("v1.2.0", "app-v1.2.0"), for putting tags in order.
fn loose(tag: &str) -> Option<Version> {
    let t = tag.trim();
    Version::parse(&t[t.find(|c: char| c.is_ascii_digit())?..]).ok()
}

/// Newest version first; tags that aren't versions last, as they came.
/// (git's own version sort puts v0.2.0-beta.3 above the finished v0.2.0.)
pub fn newest_first(mut tags: Vec<String>) -> Vec<String> {
    tags.sort_by_cached_key(|t| std::cmp::Reverse(loose(t)));
    tags
}

/// What a tag's label makes it: "Release candidate", "Alpha", "Beta" for
/// any other label, or None for a finished version.
pub fn pre_name(tag: &str) -> Option<&'static str> {
    let v = loose(tag)?;
    let word: String = v
        .pre
        .as_str()
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    match word.to_ascii_lowercase().as_str() {
        _ if v.pre.is_empty() => None,
        "rc" => Some("Release candidate"),
        "alpha" => Some("Alpha"),
        _ => Some("Beta"),
    }
}

/// The short badge for a version: RC, ALPHA, BETA or STABLE.
pub fn badge(tag: &str, channel: Channel) -> &'static str {
    match (pre_name(tag), channel) {
        (Some("Release candidate"), _) => "RC",
        (Some("Alpha"), _) => "ALPHA",
        (Some(_), _) => Channel::Beta.label(),
        (None, c) => c.label(),
    }
}

fn with_label(v: &Version, label: &str) -> Version {
    let mut v = Version::new(v.major, v.minor, v.patch);
    v.pre = Prerelease::new(label).unwrap_or(Prerelease::EMPTY);
    v
}

/// The pre-release after this one, keeping its label: beta.3 → beta.4,
/// rc.1 → rc.2, rc1 → rc2, and a label with no number starts one.
fn next_pre(v: &Version) -> Version {
    let p = v.pre.as_str();
    let digits = p.len() - p.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (label, n) = p.split_at(p.len() - digits);
    let next = match n.parse::<u64>() {
        Ok(n) => format!("{label}{}", n + 1),
        Err(_) => format!("{p}.1"),
    };
    with_label(v, &next)
}

/// The newest finished version, and the newest pre-release if it's newer
/// than that (the version being worked on).
fn newest(tags: &[String], prefix: &str) -> (Option<Version>, Option<Version>) {
    let all = || tags.iter().filter_map(|t| parse_tag(t, prefix));
    let stable = all().filter(|v| v.pre.is_empty()).max();
    let open = all()
        .filter(|v| !v.pre.is_empty())
        .max()
        .filter(|v| stable.as_ref().is_none_or(|s| v > s));
    (stable, open)
}

/// Suggest the next tag from existing tags.
pub fn suggest(tags: &[String], channel: Channel, prefix: &str) -> String {
    let (stable, open) = newest(tags, prefix);
    let v = match (channel, &open) {
        (Channel::Stable, Some(o)) => Version::new(o.major, o.minor, o.patch),
        (Channel::Beta, Some(o)) => next_pre(o),
        (_, None) => {
            let next = match &stable {
                Some(v) => Version::new(v.major, v.minor + 1, 0),
                None => Version::new(0, 1, 0),
            };
            if channel == Channel::Beta {
                with_label(&next, "beta.1")
            } else {
                next
            }
        }
    };
    format!("{prefix}{v}")
}

/// Check a tag: valid semver after the prefix, matching the channel, unused.
pub fn validate(
    tag: &str,
    channel: Channel,
    prefix: &str,
    existing: &[String],
) -> Result<(), String> {
    let t = tag.trim();
    if t.is_empty() {
        return Ok(()); // no tag is fine
    }
    if t.contains(char::is_whitespace) {
        return Err("Tags can't contain spaces.".into());
    }
    if !prefix.is_empty() && !t.starts_with(prefix) {
        return Err(format!(
            "Tags should start with \"{prefix}\", e.g. {prefix}0.1.0."
        ));
    }
    let v = parse_tag(t, prefix)
        .ok_or_else(|| format!("\"{t}\" isn't a version number like {prefix}1.2.0."))?;
    match channel {
        Channel::Beta if v.pre.is_empty() => {
            return Err(format!(
                "A pre-release tag needs a label, e.g. {prefix}{v}-beta.1 or {prefix}{v}-rc.1."
            ))
        }
        Channel::Stable if !v.pre.is_empty() => {
            return Err(
                "Stable tags can't have a label like -beta or -rc. Switch to Beta or remove it."
                    .into(),
            )
        }
        _ => {}
    }
    if existing.iter().any(|e| e == t) {
        return Err(format!("The tag {t} already exists."));
    }
    Ok(())
}

/// The newest release that `tag` would count as older than (or equal to),
/// if any. A tag like v0.1.1-beta.1 counts as older than v0.1.1, so nobody on
/// v0.1.1 would ever be offered it.
pub fn newer_existing(tag: &str, prefix: &str, existing: &[String]) -> Option<String> {
    let v = parse_tag(tag, prefix)?;
    existing
        .iter()
        .filter_map(|e| parse_tag(e, prefix).map(|ev| (ev, e.clone())))
        .filter(|(ev, e)| *ev >= v && e.trim() != tag.trim())
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, e)| e)
}

/// The newest stable and newest beta among the tags (for "Latest on GitHub").
pub fn latest(existing: &[String], prefix: &str) -> (Option<String>, Option<String>) {
    let mut stable: Option<(Version, String)> = None;
    let mut beta: Option<(Version, String)> = None;
    for e in existing {
        if let Some(v) = parse_tag(e, prefix) {
            let slot = if v.pre.is_empty() {
                &mut stable
            } else {
                &mut beta
            };
            if slot.as_ref().map(|(sv, _)| v > *sv).unwrap_or(true) {
                *slot = Some((v, e.clone()));
            }
        }
    }
    // A beta older than the newest stable isn't interesting any more.
    if let (Some((sv, _)), Some((bv, _))) = (&stable, &beta) {
        if bv < sv {
            beta = None;
        }
    }
    (stable.map(|x| x.1), beta.map(|x| x.1))
}

/// The versions worth offering next, as (what it is, tag). Each one counts as
/// newer than everything released, so none leads to "counts as older".
/// After v0.1.1: a fix (v0.1.2) or a feature (v0.2.0). While a pre-release is
/// open: the next one, a release candidate, or the finished version. A
/// project still on 0.x is offered 1.0.0 as well.
pub fn next_choices(
    existing: &[String],
    channel: Channel,
    prefix: &str,
) -> Vec<(&'static str, String)> {
    let (stable, open) = newest(existing, prefix);
    let Some(top) = open.as_ref().or(stable.as_ref()) else {
        return Vec::new(); // nothing to count on from
    };
    let beta = channel == Channel::Beta;
    let first = |v: Version| if beta { with_label(&v, "beta.1") } else { v };
    let mut out: Vec<(&'static str, Version)> = Vec::new();
    match &open {
        Some(o) if beta => {
            out.push(("Next", next_pre(o)));
            out.push(("Release candidate", with_label(o, "rc.1")));
        }
        Some(o) => out.push(("Finished", Version::new(o.major, o.minor, o.patch))),
        None => {
            let (a, b, c) = (top.major, top.minor, top.patch);
            out.push(("Next fix", first(Version::new(a, b, c + 1))));
            out.push(("Next feature", first(Version::new(a, b + 1, 0))));
        }
    }
    if top.major == 0 {
        let one = Version::new(1, 0, 0);
        out.push((
            "First full release",
            if beta { with_label(&one, "rc.1") } else { one },
        ));
    }
    // An rc.1 offered while rc.1 is already out would go backwards.
    out.retain(|(_, v)| v > top);
    out.into_iter()
        .map(|(what, v)| (what, format!("{prefix}{v}")))
        .collect()
}

pub fn default_commit_message(is_new: bool, tag: &str) -> String {
    if is_new {
        "Initial commit".into()
    } else if tag.trim().is_empty() {
        format!("Update {}", crate::util::today())
    } else {
        format!("Update to {}", tag.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn suggestions() {
        assert_eq!(suggest(&[], Channel::Stable, "v"), "v0.1.0");
        assert_eq!(suggest(&[], Channel::Beta, "v"), "v0.1.0-beta.1");
        assert_eq!(suggest(&t(&["v0.1.0"]), Channel::Stable, "v"), "v0.2.0");
        assert_eq!(
            suggest(&t(&["v0.1.0"]), Channel::Beta, "v"),
            "v0.2.0-beta.1"
        );
        assert_eq!(
            suggest(&t(&["v0.1.0", "v0.2.0-beta.1"]), Channel::Beta, "v"),
            "v0.2.0-beta.2"
        );
        assert_eq!(
            suggest(&t(&["v0.1.0", "v0.2.0-beta.3"]), Channel::Stable, "v"),
            "v0.2.0"
        );
        assert_eq!(
            suggest(&t(&["v0.2.0", "v0.2.0-beta.3"]), Channel::Beta, "v"),
            "v0.3.0-beta.1"
        );
        assert_eq!(
            suggest(&t(&["junk", "v1.4.2"]), Channel::Stable, "v"),
            "v1.5.0"
        );
    }

    #[test]
    fn validation() {
        let existing = t(&["v0.1.0"]);
        assert!(validate("", Channel::Stable, "v", &existing).is_ok());
        assert!(validate("v0.2.0", Channel::Stable, "v", &existing).is_ok());
        assert!(validate("v0.1.0", Channel::Stable, "v", &existing).is_err());
        assert!(validate("v0.2.0", Channel::Beta, "v", &existing).is_err());
        assert!(validate("v0.2.0-beta.1", Channel::Stable, "v", &existing).is_err());
        assert!(validate("0.2.0", Channel::Stable, "v", &existing).is_err());
        assert!(validate("v 1", Channel::Stable, "v", &existing).is_err());
        assert!(validate("v0.2.0-beta.1", Channel::Beta, "v", &existing).is_ok());
    }
}

/// The project's notes for `tag` from its CHANGELOG (CHANGELOG.md, CHANGES.md,
/// HISTORY.md, any case), used as the GitHub release notes. A heading like
/// "## [0.2.0] - 2026-11-24" or "## v0.2.0" starts the section; it ends at the
/// next heading of the same or a higher level.
pub fn changelog_notes(dir: &std::path::Path, tag: &str) -> Option<String> {
    let version = tag.trim().trim_start_matches('v');
    if version.is_empty() {
        return None;
    }
    let file = std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        matches!(
            n.as_str(),
            "changelog.md" | "changes.md" | "history.md" | "changelog"
        )
        .then(|| e.path())
    })?;
    let meta = std::fs::metadata(&file).ok()?;
    if meta.len() > 2_000_000 {
        return None;
    }
    let text = std::fs::read_to_string(&file).ok()?;
    let ver_re = regex::Regex::new(&format!(
        r"(^|[^0-9A-Za-z.])v?{}($|[^0-9A-Za-z.\-])",
        regex::escape(version)
    ))
    .ok()?;
    let mut level = 0usize;
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines() {
        let hashes = line.chars().take_while(|c| *c == '#').count();
        let is_heading = hashes > 0 && line[hashes..].starts_with(' ');
        if level == 0 {
            if is_heading && ver_re.is_match(&line[hashes..]) {
                level = hashes;
            }
            continue;
        }
        if is_heading && hashes <= level {
            break;
        }
        out.push(line);
    }
    let notes = out.join("\n").trim().to_string();
    if notes.is_empty() {
        return None;
    }
    let notes: String = notes.chars().take(20_000).collect();
    Some(notes)
}

#[cfg(test)]
mod next_tests {
    use super::*;

    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn older_tags_are_caught() {
        let t = tags(&["v0.1.0", "v0.1.1"]);
        assert_eq!(
            newer_existing("v0.1.1-beta.1", "v", &t).as_deref(),
            Some("v0.1.1")
        );
        assert_eq!(
            newer_existing("v0.1.0-beta.9", "v", &t).as_deref(),
            Some("v0.1.1")
        );
        assert_eq!(newer_existing("v0.1.2-beta.1", "v", &t), None);
        assert_eq!(newer_existing("v0.2.0", "v", &t), None);
    }

    fn offered(t: &[&str], c: Channel) -> Vec<String> {
        next_choices(&tags(t), c, "v")
            .into_iter()
            .map(|(what, tag)| format!("{what}: {tag}"))
            .collect()
    }

    #[test]
    fn next_versions_after_a_release() {
        let t = ["v1.1.0", "v1.1.1"];
        assert_eq!(
            offered(&t, Channel::Beta),
            ["Next fix: v1.1.2-beta.1", "Next feature: v1.2.0-beta.1"]
        );
        assert_eq!(
            offered(&t, Channel::Stable),
            ["Next fix: v1.1.2", "Next feature: v1.2.0"]
        );
        assert!(offered(&[], Channel::Beta).is_empty());
        assert_eq!(
            offered(&["v0.4.0"], Channel::Stable).last().unwrap(),
            "First full release: v1.0.0"
        );
    }

    /// Only betas so far (StowLock itself): counts on from them. It used to
    /// offer v0.0.1-beta.1 and v0.1.0-beta.1.
    #[test]
    fn next_versions_with_only_betas() {
        let t = ["v0.6.0-beta.9", "v0.6.0-beta.15", "v0.5.0-beta.2"];
        assert_eq!(
            offered(&t, Channel::Beta),
            [
                "Next: v0.6.0-beta.16",
                "Release candidate: v0.6.0-rc.1",
                "First full release: v1.0.0-rc.1"
            ]
        );
        assert_eq!(
            offered(&t, Channel::Stable),
            ["Finished: v0.6.0", "First full release: v1.0.0"]
        );
    }

    #[test]
    fn release_candidates_count_on() {
        let t = ["v0.9.0", "v1.0.0-beta.9", "v1.0.0-rc.1"];
        assert_eq!(offered(&t, Channel::Beta), ["Next: v1.0.0-rc.2"]);
        assert_eq!(offered(&t, Channel::Stable), ["Finished: v1.0.0"]);
        assert_eq!(suggest(&tags(&t), Channel::Beta, "v"), "v1.0.0-rc.2");
        assert_eq!(suggest(&tags(&t), Channel::Stable, "v"), "v1.0.0");
        let odd = |v: &str| next_pre(&Version::parse(v).unwrap()).to_string();
        assert_eq!(odd("1.0.0-rc1"), "1.0.0-rc2");
        assert_eq!(odd("1.0.0-alpha.9"), "1.0.0-alpha.10");
        assert_eq!(odd("1.0.0-nightly"), "1.0.0-nightly.1");
        assert!(validate("v1.0.0-rc.1", Channel::Beta, "v", &[]).is_ok());
        assert!(validate("v1.0.0-rc.1", Channel::Stable, "v", &[]).is_err());
    }

    /// Whatever is out, nothing offered counts as older than it.
    #[test]
    fn nothing_offered_is_older() {
        for t in [
            &["v0.15.3", "v0.16.0-beta.10"][..],
            &["v0.2.0", "v0.2.0-beta.3"],
            &["v1.0.0-rc.2", "v0.9.9"],
            &["v2.0.0-alpha.1", "v1.4.2"],
        ] {
            for c in [Channel::Stable, Channel::Beta] {
                for (_, tag) in next_choices(&tags(t), c, "v") {
                    assert_eq!(newer_existing(&tag, "v", &tags(t)), None, "{tag} {t:?}");
                    assert!(validate(&tag, c, "v", &tags(t)).is_ok(), "{tag} {t:?}");
                }
            }
        }
    }

    #[test]
    fn labels_and_order() {
        assert_eq!(pre_name("v1.0.0-rc.1"), Some("Release candidate"));
        assert_eq!(pre_name("app-v1.0.0-RC2"), Some("Release candidate"));
        assert_eq!(pre_name("v1.0.0-beta.1"), Some("Beta"));
        assert_eq!(pre_name("v1.0.0"), None);
        assert_eq!(badge("v1.0.0-rc.1", Channel::Beta), "RC");
        assert_eq!(badge("v1.0.0", Channel::Stable), "STABLE");
        assert_eq!(
            newest_first(tags(&[
                "old",
                "v0.2.0-beta.3",
                "v0.10.0-rc.1",
                "v0.2.0",
                "v0.10.0-beta.2"
            ])),
            [
                "v0.10.0-rc.1",
                "v0.10.0-beta.2",
                "v0.2.0",
                "v0.2.0-beta.3",
                "old"
            ]
        );
    }

    #[test]
    fn latest_on_github() {
        let t = tags(&[
            "v0.1.0",
            "v0.1.1",
            "v0.2.0-beta.2",
            "v0.2.0-beta.1",
            "v0.1.1-beta.3",
        ]);
        assert_eq!(
            latest(&t, "v"),
            (Some("v0.1.1".into()), Some("v0.2.0-beta.2".into()))
        );
        let old_beta = tags(&["v0.1.1", "v0.1.1-beta.3"]);
        assert_eq!(latest(&old_beta, "v"), (Some("v0.1.1".into()), None));
    }
}

#[cfg(test)]
mod changelog_tests {
    use super::*;

    #[test]
    fn finds_the_section_for_a_version() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join("CHANGELOG.md"),
            "# Changelog\n\n## [Unreleased]\n- wip\n\n## [0.1.0-beta.4] - 2026-11-24\n### Added\n- Push review step\n\n### Fixed\n- Updates work for private repos\n\n## [0.1.0] - 2026-10-01\n- First\n",
        )
        .unwrap();
        let n = changelog_notes(d.path(), "v0.1.0-beta.4").unwrap();
        assert!(n.starts_with("### Added"));
        assert!(n.contains("Updates work for private repos"));
        assert!(!n.contains("First"), "stops at the next version");
        // 0.1.0 must not match the 0.1.0-beta.4 heading.
        assert_eq!(
            changelog_notes(d.path(), "v0.1.0").as_deref(),
            Some("- First")
        );
        assert_eq!(changelog_notes(d.path(), "v9.9.9"), None);
    }

    #[test]
    fn no_changelog_means_no_notes() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(changelog_notes(d.path(), "v1.0.0"), None);
        std::fs::write(d.path().join("changes.md"), "## v1.0.0\n\n").unwrap();
        assert_eq!(
            changelog_notes(d.path(), "v1.0.0"),
            None,
            "an empty section"
        );
    }
}
