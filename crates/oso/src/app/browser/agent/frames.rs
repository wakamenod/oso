//! Which frames of a page an agent reads and acts in (ADR 0206, B6a and B6c, as amended), told
//! from the lists Chromium gives: `Page.getFrameTree`, of the frames of one process, and
//! `Target.getTargets`, of those in a process of their own, as another site's are.
//!
//! Must not depend on: the app or CEF; this reads the answers' values only.
//!
//! - On a page of the person's, only frames at a host and port the person let the agent in
//!   ([`Hosts::Only`]): for a loan, those its question named; for a page read unlent (ADR 0293),
//!   the page's own. On an agent's own page, whose every load its list bounds, any web host.
//! - A frame is reached only through frames that are let in themselves. An extension's frame
//!   never is. A frame that holds what its parent wrote (`about:srcdoc`, `about:blank`) is of
//!   its parent's host.
//! - The answers are a site's: at most [`MOST_FRAMES`] frames, [`MOST_DEPTH`] deep, and
//!   [`MOST_LISTED`] targets looked at. The list of targets holds every page's: only this page's,
//!   by their parents' ids, are used.

use serde_json::Value;

use super::lending::lent_site;

/// The most child frames read of a page.
pub(super) const MOST_FRAMES: usize = 15;
/// How deep child frames are read below the main frame.
pub(super) const MOST_DEPTH: usize = 3;
/// The most bytes of a frame's, a target's or a loader's id kept.
const MOST_ID: usize = 128;
/// The most targets of the browser's list looked at.
const MOST_LISTED: usize = 512;

/// The hosts, each with its port if it has one, whose frames an agent may read in a page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Hosts {
    /// No frame.
    #[default]
    None,
    /// Any web host's: an agent's own page.
    Any,
    /// These only: a page of the person's.
    Only(Vec<String>),
}

impl Hosts {
    pub(super) fn let_in(&self, host: &str) -> bool {
        match self {
            Self::None => false,
            Self::Any => true,
            Self::Only(hosts) => hosts.iter().any(|held| held == host),
        }
    }
}

/// A frame an agent may read, and the document it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Frame {
    pub(super) id: String,
    /// The id of its document's load, which another document has another of.
    pub(super) loader: String,
    /// The host and port its document is of.
    pub(super) host: String,
    /// The target its process is reached through, if it is not the page's own.
    pub(super) target: Option<String>,
    pub(super) depth: usize,
}

/// A frame in a process of its own, as the browser's list gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) id: String,
    parent: String,
    address: String,
}

/// The frames of one process: the first, then those below it that are let in, and the hosts of
/// those that are not.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Listed {
    pub(super) frames: Vec<Frame>,
    pub(super) kept_out: Vec<String>,
}

/// The host the document at `address` is of, in a frame of a document of `parent`'s; `None` for
/// one of no web host, as an extension's.
fn host_at(address: &str, parent: &str) -> Option<String> {
    let plain = address.split(['#', '?']).next().unwrap_or_default();
    if matches!(plain, "about:srcdoc" | "about:blank" | "") {
        return Some(parent.to_owned());
    }
    lent_site(address.strip_prefix("blob:").unwrap_or(address))
}

/// The frames of the `Page.getFrameTree` answer `answer`, whose first frame is at `depth` in a
/// document of `parent`'s, reached through `target`: none if the first is not let in by `hosts`.
pub(super) fn listed(
    answer: &Value,
    (parent, depth): (&str, usize),
    target: Option<&str>,
    hosts: &Hosts,
) -> Listed {
    let mut out = Listed::default();
    let Some(tree) = answer.get("frameTree") else {
        return out;
    };
    let mut stack: Vec<(&Value, String, usize)> = vec![(tree, parent.to_owned(), depth)];
    while let Some((tree, parent, depth)) = stack.pop() {
        if out.frames.len() > MOST_FRAMES {
            break;
        }
        let text = |name: &str| tree.get("frame")?.get(name)?.as_str();
        let Some(host) = text("url").and_then(|address| host_at(address, &parent)) else {
            continue;
        };
        if !hosts.let_in(&host) {
            out.kept_out.push(host);
            continue;
        }
        let (Some(id), Some(loader)) = (
            text("id").and_then(kept_id),
            text("loaderId").and_then(kept_id),
        ) else {
            continue;
        };
        if depth < MOST_DEPTH {
            let children = (tree.get("childFrames").and_then(Value::as_array))
                .into_iter()
                .flatten();
            stack.extend(children.rev().map(|child| (child, host.clone(), depth + 1)));
        }
        out.frames.push(Frame {
            id,
            loader,
            host,
            target: target.map(str::to_owned),
            depth,
        });
    }
    out
}

/// The frames in processes of their own in the `Target.getTargets` answer `answer`.
pub(super) fn targets(answer: &Value) -> Vec<Target> {
    (answer.get("targetInfos").and_then(Value::as_array))
        .into_iter()
        .flatten()
        .take(MOST_LISTED)
        .filter(|info| info.get("type").and_then(Value::as_str) == Some("iframe"))
        .filter_map(|info| {
            let text = |name: &str| info.get(name).and_then(Value::as_str);
            Some(Target {
                id: kept_id(text("targetId")?)?,
                parent: kept_id(text("parentFrameId")?)?,
                address: text("url")?.to_owned(),
            })
        })
        .collect()
}

/// Those of `targets` right below `frame`, each with the host its address says, if it has one.
pub(super) fn below<'a>(
    targets: &'a [Target],
    frame: &'a Frame,
) -> impl Iterator<Item = (&'a Target, String)> + 'a {
    (targets.iter())
        .filter(|target| target.parent == frame.id && frame.depth < MOST_DEPTH)
        .filter_map(|target| Some((target, host_at(&target.address, &frame.host)?)))
}

/// The hosts of the frames of a page, `tree` and `targets` as Chromium lists them, but for `site`,
/// the page's own: those of `shown`, in its order, first.
pub(super) fn hosts_of(
    tree: &Value,
    targets: &[Target],
    site: &str,
    shown: &[String],
) -> Vec<String> {
    let mut frames = listed(tree, (site, 0), None, &Hosts::Any).frames;
    let mut at = 0;
    while at < frames.len() && frames.len() <= MOST_FRAMES {
        let found: Vec<Frame> = below(targets, &frames[at])
            .filter(|(target, _)| frames.iter().all(|frame| frame.id != target.id))
            .map(|(target, host)| Frame {
                id: target.id.clone(),
                loader: String::new(),
                host,
                target: None,
                depth: frames[at].depth + 1,
            })
            .collect();
        frames.extend(found);
        at += 1;
    }
    let mut hosts: Vec<String> = Vec::new();
    for frame in frames {
        if frame.host != site && !hosts.contains(&frame.host) {
            hosts.push(frame.host);
        }
    }
    hosts.sort_by_key(|host| {
        (shown.iter())
            .position(|held| held == host)
            .unwrap_or(usize::MAX)
    });
    hosts
}

/// `id`, if of a kept length.
fn kept_id(id: &str) -> Option<String> {
    (!id.is_empty() && id.len() <= MOST_ID).then(|| id.to_owned())
}

/// The base and the fragment of `address`, if it differs from `shown`, the address a page shows,
/// in no more than its fragment.
pub(super) fn fragment_of(shown: &str, address: &str) -> Option<(String, String)> {
    let (base, fragment) = address.split_once('#')?;
    let here = shown.split('#').next()?;
    (base == here).then(|| (base.to_owned(), fragment.to_owned()))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Hosts, MOST_FRAMES, fragment_of, hosts_of, listed, targets};

    fn tree(id: &str, address: &str, children: &[Value]) -> Value {
        json!({
            "frame": { "id": id, "loaderId": format!("L{id}"), "url": address },
            "childFrames": children,
        })
    }

    fn ids(page: &Value, hosts: &Hosts) -> Vec<String> {
        (listed(page, ("a.test", 0), None, hosts).frames.into_iter())
            .map(|frame| frame.id)
            .collect()
    }

    fn only(hosts: &[&str]) -> Hosts {
        Hosts::Only(hosts.iter().map(|&host| host.to_owned()).collect())
    }

    #[test]
    fn a_person_s_page_gives_only_the_frames_at_the_hosts_let_in() {
        let page = json!({ "frameTree": tree("main", "https://a.test/doc", &[
            tree("same", "https://a.test/f", &[tree("written", "about:srcdoc", &[])]),
            tree("port", "https://a.test:8443/", &[]),
            tree("sub", "https://b.a.test/", &[]),
            // A frame let in, inside one that is not, is not reached.
            tree("other", "https://ads.test/", &[tree("inner", "https://a.test/", &[])]),
            tree("data", "data:text/html,x", &[]),
            tree("extension", "chrome-extension://abc/menu.html", &[]),
        ]) });
        assert_eq!(ids(&page, &only(&["a.test"])), ["main", "same", "written"]);
        assert_eq!(
            ids(&page, &only(&["a.test", "b.a.test"])),
            ["main", "same", "written", "sub"]
        );
        assert_eq!(
            ids(&page, &Hosts::Any),
            ["main", "same", "written", "port", "sub", "other", "inner"]
        );
        let out = listed(&page, ("a.test", 0), None, &only(&["a.test"])).kept_out;
        assert_eq!(out, ["a.test:8443", "b.a.test", "ads.test"]);
        // The page moved to another site: none of it.
        assert!(ids(&page, &only(&["other.test"])).is_empty());
        assert!(ids(&page, &Hosts::None).is_empty());
        assert!(ids(&json!({"frameTree": 3}), &Hosts::Any).is_empty());
    }

    #[test]
    fn frames_are_bounded_in_number_and_depth() {
        let many: Vec<Value> = (0..40)
            .map(|n| tree(&n.to_string(), "https://a.test/", &[]))
            .collect();
        let page = json!({ "frameTree": tree("main", "https://a.test/", &many) });
        assert_eq!(ids(&page, &Hosts::Any).len(), MOST_FRAMES + 1);
        let mut deep = tree("5", "https://a.test/", &[]);
        for n in (1..5).rev() {
            deep = tree(&n.to_string(), "https://a.test/", &[deep]);
        }
        let page = json!({ "frameTree": tree("main", "https://a.test/", &[deep]) });
        assert_eq!(ids(&page, &Hosts::Any), ["main", "1", "2", "3"]);
    }

    #[test]
    fn a_page_s_frame_hosts_are_its_own_the_ones_shown_first() {
        let page = json!({ "frameTree": tree("main", "https://a.test/", &[
            tree("same", "https://a.test/f", &[]),
        ]) });
        let target = |id: &str, parent: &str, address: &str| json!({"type": "iframe", "targetId": id, "parentFrameId": parent, "url": address});
        let list = json!({ "targetInfos": [
            target("deep", "pay", "https://bank.test/"),
            target("pay", "main", "https://pay.test/"),
            target("doc", "same", "https://doc.test/x"),
            target("again", "main", "https://doc.test/y"),
            target("theirs", "another page's", "https://secret.test/"),
            target("extension", "main", "chrome-extension://abc/menu.html"),
            json!({"type": "page", "targetId": "p", "parentFrameId": "main", "url": "https://p.test/"}),
        ] });
        let targets = targets(&list);
        assert_eq!(
            hosts_of(&page, &targets, "a.test", &["doc.test".into()]),
            ["doc.test", "pay.test", "bank.test"]
        );
        assert!(hosts_of(&page, &[], "a.test", &["doc.test".into()]).is_empty());
    }

    #[test]
    fn only_a_change_of_the_fragment_is_one() {
        let shown = "https://a.test/doc?v=1#ch01";
        assert_eq!(
            fragment_of(shown, "https://a.test/doc?v=1#ch06"),
            Some(("https://a.test/doc?v=1".into(), "ch06".into()))
        );
        assert_eq!(
            fragment_of("https://a.test/", "https://a.test/#a#b"),
            Some(("https://a.test/".into(), "a#b".into()))
        );
        for other in [
            "https://a.test/doc?v=1",
            "https://a.test/doc?v=2#ch06",
            "https://a.test/other#ch06",
            "http://a.test/doc?v=1#ch06",
            "https://a.test.evil.test/doc?v=1#ch06",
            "#ch06",
        ] {
            assert_eq!(fragment_of(shown, other), None, "{other}");
        }
    }
}
