//! What happened to an object.

use std::{collections::HashSet, fmt};

use anyhow::Result;
use k8s_openapi::jiff::Timestamp;
use serde::Deserialize;

use super::{Resource, age::age, table::parse::null_to_default, usage::Pod};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub is_warning: bool,
    pub reason: String,
    pub message: String,
    /// What it happened to, such as `pod/web`.
    pub object: String,
    /// How often it happened.
    pub count: u32,
    /// When it happened last.
    pub time: Option<Timestamp>,
}

#[derive(Deserialize)]
struct List {
    #[serde(default, deserialize_with = "null_to_default")]
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    involved_object: Involved,
    metadata: Metadata,
    reason: Option<String>,
    message: Option<String>,
    r#type: Option<String>,
    count: Option<u32>,
    first_timestamp: Option<Timestamp>,
    last_timestamp: Option<Timestamp>,
    event_time: Option<Timestamp>,
    series: Option<Series>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    creation_timestamp: Option<Timestamp>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Series {
    count: Option<u32>,
    last_observed_time: Option<Timestamp>,
}

#[derive(Deserialize)]
struct Involved {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    name: String,
}

impl Resource {
    pub(super) fn events() -> Self {
        Self {
            group: String::new(),
            version: "v1".into(),
            plural: "events".into(),
            singular: "event".into(),
            kind: "Event".into(),
            short_names: Vec::new(),
            namespaced: true,
        }
    }
}

/// The kinds and names of some objects.
pub(super) type Names = HashSet<(String, String)>;

/// The names of pods, and of what they belong to, such as the replica sets of a deployment.
pub(super) fn names_of(pods: &[Pod]) -> impl Iterator<Item = (String, String)> {
    pods.iter().flat_map(|pod| {
        let owners = pod.metadata.owners.iter();
        owners
            .map(|owner| (owner.kind.clone(), owner.name.clone()))
            .chain([("Pod".to_string(), pod.metadata.name.clone())])
    })
}

/// Reads a list of events, the latest of which come first. Leaves out those of objects that are not
/// among `names`, if given.
pub(super) fn parse_events(json: &str, names: Option<&Names>) -> Result<Vec<Event>> {
    let mut events: Vec<_> = serde_json::from_str::<List>(json)?
        .items
        .into_iter()
        .filter(|item| {
            let Involved { kind, name } = &item.involved_object;
            names.is_none_or(|names| names.contains(&(kind.clone(), name.clone())))
        })
        .map(Event::from)
        .collect();
    events.sort_by_key(|event| std::cmp::Reverse(event.time));
    Ok(events)
}

impl Event {
    /// How long ago it happened last, such as `5m`.
    pub fn age(&self) -> Option<String> {
        let seconds = Timestamp::now().duration_since(self.time?).as_secs();
        Some(age(seconds))
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let kind = if self.is_warning { "Warning" } else { "Normal" };
        let time = self.time.map(|time| time.to_string()).unwrap_or_default();
        let Self {
            reason,
            message,
            object,
            count,
            ..
        } = self;
        write!(f, "{time}\t{kind}\t{reason}\t{object}\t×{count}\t{message}")
    }
}

impl From<Item> for Event {
    fn from(item: Item) -> Self {
        let Involved { kind, name } = item.involved_object;
        let series = item.series;
        Self {
            is_warning: item.r#type.as_deref() == Some("Warning"),
            reason: item.reason.unwrap_or_default(),
            message: item.message.unwrap_or_default().trim().to_string(),
            object: format!("{}/{name}", kind.to_lowercase()),
            count: series
                .as_ref()
                .and_then(|series| series.count)
                .or(item.count)
                .unwrap_or(1),
            time: series
                .and_then(|series| series.last_observed_time)
                .or(item.last_timestamp)
                .or(item.event_time)
                .or(item.first_timestamp)
                .or(item.metadata.creation_timestamp),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENTS: &str = r#"{"items":[
        {"metadata":{},"involvedObject":{"kind":"Pod","name":"web-1"},"type":"Normal","reason":"Pulled",
            "message":"ok\n","firstTimestamp":"2026-01-01T00:00:00Z","lastTimestamp":null},
        {"metadata":{},"involvedObject":{"kind":"Pod","name":"web-1"},"type":"Warning","reason":"BackOff","count":3,
            "lastTimestamp":"2026-01-01T00:05:00Z"},
        {"metadata":{"creationTimestamp":"2026-01-01T00:09:00Z"},"involvedObject":{"kind":"Pod","name":"api"},
            "eventTime":"2026-01-01T00:06:00.123456Z","series":{"count":7}}]}"#;

    #[test]
    fn reads_the_latest_events_first() {
        let events = parse_events(EVENTS, None).unwrap();
        let summary: Vec<_> = events
            .iter()
            .map(|event| (event.object.as_str(), event.count, event.is_warning))
            .collect();
        assert_eq!(
            summary,
            [
                ("pod/api", 7, false),
                ("pod/web-1", 3, true),
                ("pod/web-1", 1, false)
            ]
        );
        assert_eq!(events[2].message, "ok");
        assert!(parse_events(r#"{"items":[]}"#, None).unwrap().is_empty());
    }

    #[test]
    fn leaves_out_events_of_others() {
        let names = Names::from([("Pod".into(), "web-1".into())]);
        assert_eq!(parse_events(EVENTS, Some(&names)).unwrap().len(), 2);
    }
}
