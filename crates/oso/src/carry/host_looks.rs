//! What an `oso-restart` asks the new oso about the native sessions' hosts before the export,
//! and what it answers (ADR 0312, "The hosts looked at before a restart, as amended"): the
//! instance going names each host it has, and the new oso looks at each and says whether it
//! could attach it, so that a session whose host it could not is never let go of.
//!
//! Must not depend on: `app` or `sessions`; these are values. The caller looks at the hosts,
//! and the app decides what becomes of a session.
//!
//! - Only a clear no ends a session: a host not looked at, one that did not answer in time, an
//!   answer missing for one, and a word not known are each [`Look::Unknown`], whose session
//!   goes over as it did before.
//! - An answer is read for the hosts asked about alone, the first for each: a process ID not
//!   asked about is passed over. An answer of another shape is no answer, and stops the restart.

// The restart needs the pair, which only Unix has for now; its parts are tested everywhere.
#![cfg_attr(not(unix), allow(dead_code, reason = "oso-restart runs on Unix only"))]

use serde_json::{Map, Value, json};

use super::natives::MAX_NATIVE_RESUMES;

/// The most hosts a restart asks about, as many sessions as a state resumes: one past them goes
/// over as before.
pub const MAX_HOSTS: usize = MAX_NATIVE_RESUMES;

/// A host the instance going has: its process ID, and the id of the session it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostAsked {
    pub pid: u32,
    pub session: String,
}

/// What the new oso's look at a host says of attaching it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// It could: the host is this session's, and proven.
    Attaches,
    /// It could not: the session cannot go over as it runs.
    Cannot,
    /// The look did not tell.
    Unknown,
}

impl Look {
    fn word(self) -> &'static str {
        match self {
            Self::Attaches => "attaches",
            Self::Cannot => "cannot",
            Self::Unknown => "unknown",
        }
    }

    /// What `word` says: one not known cannot tell.
    fn of(word: &str) -> Self {
        [Self::Attaches, Self::Cannot]
            .into_iter()
            .find(|look| look.word() == word)
            .unwrap_or(Self::Unknown)
    }
}

/// Looks at the hosts asked about, in the new oso: given by the app, as it knows the hosts.
/// It returns in its own time limit, with an answer or none for each.
pub type Looker = Box<dyn Fn(Vec<HostAsked>) -> Vec<(u32, Look)> + Send>;

/// The fields that ask about `hosts`, the first [`MAX_HOSTS`].
pub fn ask(hosts: &[HostAsked]) -> Value {
    let hosts: Vec<Value> = (hosts.iter().take(MAX_HOSTS))
        .map(|host| json!({ "pid": host.pid, "session": host.session }))
        .collect();
    json!({ "hosts": hosts })
}

/// The hosts an ask's `fields` name, which [`ask`] wrote, or why they do not read.
pub fn asked(fields: &Map<String, Value>) -> Result<Vec<HostAsked>, String> {
    let hosts = (fields.get("hosts").and_then(Value::as_array)).ok_or("no hosts were named")?;
    if hosts.len() > MAX_HOSTS {
        return Err(format!("more than {MAX_HOSTS} hosts were named"));
    }
    (hosts.iter())
        .map(|host| {
            Some(HostAsked {
                pid: host["pid"]
                    .as_u64()
                    .and_then(|pid| u32::try_from(pid).ok())?,
                session: host["session"].as_str()?.to_owned(),
            })
        })
        .collect::<Option<_>>()
        .ok_or_else(|| "a host does not read".into())
}

/// The answer that says `looks`.
pub fn answer(looks: &[(u32, Look)]) -> Value {
    let looks: Vec<Value> = (looks.iter())
        .map(|(pid, look)| json!({ "pid": pid, "look": look.word() }))
        .collect();
    json!({ "looks": looks })
}

/// What `answer` says of each of `hosts`, in their order, or why it is no answer.
pub fn answered(answer: &Value, hosts: &[HostAsked]) -> Result<Vec<(u32, Look)>, String> {
    let looks = (answer["looks"].as_array()).ok_or("it did not say what it found")?;
    Ok((hosts.iter().take(MAX_HOSTS))
        .map(|host| {
            let look = (looks.iter())
                .find(|look| look["pid"].as_u64() == Some(host.pid.into()))
                .and_then(|look| look["look"].as_str())
                .map_or(Look::Unknown, Look::of);
            (host.pid, look)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{HostAsked, Look, MAX_HOSTS, answer, answered, ask, asked};

    fn hosts(pids: impl IntoIterator<Item = u32>) -> Vec<HostAsked> {
        (pids.into_iter())
            .map(|pid| HostAsked {
                pid,
                session: format!("session-{pid}"),
            })
            .collect()
    }

    /// What the new oso reads of an ask's fields.
    fn read(fields: Value) -> Result<Vec<HostAsked>, String> {
        let Value::Object(fields) = fields else {
            panic!("an object");
        };
        asked(&fields)
    }

    #[test]
    fn the_hosts_asked_about_read_as_they_were_named_at_most_64() {
        let some = hosts([7, 9]);
        assert_eq!(read(ask(&some)).unwrap(), some);
        assert_eq!(read(ask(&[])).unwrap(), []);
        let many = hosts(1..=65);
        assert_eq!(read(ask(&many)).unwrap(), many[..MAX_HOSTS]);
        // One that named more is not this build's.
        let past = json!({ "hosts": vec![json!({ "pid": 1, "session": "a" }); 65] });
        assert!(read(past).is_err());
    }

    #[test]
    fn hosts_that_do_not_read_are_refused() {
        for fields in [
            json!({}),
            json!({ "hosts": 3 }),
            json!({ "hosts": [{ "pid": 1 }] }),
            json!({ "hosts": [{ "pid": -1, "session": "a" }] }),
            json!({ "hosts": [{ "pid": u64::MAX, "session": "a" }] }),
            json!({ "hosts": ["a"] }),
        ] {
            assert!(read(fields.clone()).is_err(), "{fields}");
        }
    }

    #[test]
    fn each_look_comes_back_as_it_was_said() {
        let looks = [(1, Look::Attaches), (2, Look::Cannot), (3, Look::Unknown)];
        assert_eq!(answered(&answer(&looks), &hosts(1..=3)).unwrap(), looks);
    }

    /// A host not answered for, or with a word or a shape not known, cannot be told, and one
    /// not asked about is passed over: none of them ends a session.
    #[test]
    fn what_an_answer_does_not_say_clearly_is_unknown() {
        let answer = json!({ "looks": [
            { "pid": 1, "look": "perhaps" },
            { "pid": 2, "look": 5 },
            { "pid": 99, "look": "cannot" },
            { "pid": "3", "look": "cannot" },
            "cannot",
            { "pid": 5, "look": "attaches" },
            { "pid": 5, "look": "cannot" },
        ] });
        let looks = answered(&answer, &hosts(1..=5)).unwrap();
        assert_eq!(looks[..4], [1, 2, 3, 4].map(|pid| (pid, Look::Unknown)));
        assert_eq!(looks[4], (5, Look::Attaches), "the first of two");
    }

    #[test]
    fn an_answer_of_another_shape_is_none() {
        for answer in [json!(null), json!({}), json!({ "looks": "all" }), json!([])] {
            assert!(answered(&answer, &hosts([1])).is_err(), "{answer}");
        }
    }
}
