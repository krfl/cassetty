//! The Radio Browser directory (https://www.radio-browser.info). Free, no
//! key, public domain data. Be a polite client: a clear User-Agent, few
//! requests, results cached for the session and a click reported only when
//! someone actually tunes in, which is what the API asks for.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;

use super::Station;
use crate::USER_AGENT;

const DISCOVERY: &str = "https://all.api.radio-browser.info/json/servers";
/// Used when discovery fails. In October 2026 only de1 answered.
const FALLBACK_SERVERS: &[&str] = &[
    "de1.api.radio-browser.info",
    "de2.api.radio-browser.info",
    "fi1.api.radio-browser.info",
];
const PAGE: usize = 100;
const CACHE_FOR: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Name,
    Tag,
    Country,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sort {
    MostPlayed,
    MostVotes,
    Name,
    Bitrate,
}

impl Sort {
    pub fn next(self) -> Sort {
        match self {
            Sort::MostPlayed => Sort::MostVotes,
            Sort::MostVotes => Sort::Name,
            Sort::Name => Sort::Bitrate,
            Sort::Bitrate => Sort::MostPlayed,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::MostPlayed => "MOST PLAYED",
            Sort::MostVotes => "MOST VOTES",
            Sort::Name => "NAME",
            Sort::Bitrate => "BITRATE",
        }
    }

    fn params(self) -> (&'static str, bool) {
        match self {
            Sort::MostPlayed => ("clickcount", true),
            Sort::MostVotes => ("votes", true),
            Sort::Name => ("name", false),
            Sort::Bitrate => ("bitrate", true),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Query {
    pub field: Field,
    pub text: String,
    pub sort: Sort,
    pub page: usize,
}

#[derive(Deserialize)]
struct ServerEntry {
    name: String,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    stationuuid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    url_resolved: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    favicon: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    countrycode: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    bitrate: u32,
    #[serde(default)]
    votes: u32,
    #[serde(default)]
    clickcount: u32,
    #[serde(default)]
    lastcheckok: u8,
    #[serde(default)]
    hls: u8,
}

impl Raw {
    fn into_station(self) -> Station {
        let url = if self.url_resolved.trim().is_empty() {
            self.url
        } else {
            self.url_resolved
        };
        Station {
            uuid: self.stationuuid,
            name: self.name.trim().to_string(),
            url: url.trim().to_string(),
            homepage: self.homepage.trim().to_string(),
            favicon: !self.favicon.trim().is_empty(),
            tags: self
                .tags
                .split(',')
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect(),
            country_code: self.countrycode.to_ascii_uppercase(),
            country: self.country,
            place: self.state,
            language: title_case_first(&self.language),
            codec: self.codec.to_ascii_uppercase(),
            bitrate: self.bitrate,
            votes: self.votes,
            clicks: self.clickcount,
            last_check_ok: self.lastcheckok == 1,
            hls: self.hls == 1,
            note: None,
            sends_titles: None,
        }
    }
}

/// "english,french" becomes "English, French".
fn title_case_first(s: &str) -> String {
    s.split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Debug, Clone)]
pub struct Results {
    pub stations: Vec<Station>,
    /// True when the server returned a full page, so there may be more.
    pub more: bool,
}

pub struct RadioBrowser {
    agent: ureq::Agent,
    server: Mutex<Option<String>>,
    cache: Mutex<HashMap<Query, (Instant, Results)>>,
}

impl RadioBrowser {
    pub fn new() -> RadioBrowser {
        let agent = ureq::Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_global(Some(Duration::from_secs(15)))
            // offline, each server would otherwise take the full 15 s to fail
            .timeout_connect(Some(Duration::from_secs(4)))
            .build()
            .new_agent();
        RadioBrowser {
            agent,
            server: Mutex::new(None),
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn servers(&self) -> Vec<String> {
        if let Some(s) = self.server.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return vec![s];
        }
        let mut list: Vec<String> = self
            .agent
            .get(DISCOVERY)
            .call()
            .ok()
            .and_then(|r| serde_json::from_reader::<_, Vec<ServerEntry>>(r.into_body().into_reader()).ok())
            .map(|v| v.into_iter().map(|s| s.name).collect())
            .unwrap_or_default();
        list.dedup();
        for f in FALLBACK_SERVERS {
            if !list.iter().any(|s| s == f) {
                list.push(f.to_string());
            }
        }
        list
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str, params: &[(&str, String)]) -> Result<T> {
        let mut last = anyhow!("no Radio Browser server answered");
        for server in self.servers() {
            let url = format!("https://{server}{path}");
            let mut req = self.agent.get(&url);
            for (k, v) in params {
                req = req.query(*k, v);
            }
            match req.call() {
                Ok(resp) => {
                    let reader = resp.into_body().into_with_config().limit(32 * 1024 * 1024).reader();
                    let value: T = serde_json::from_reader(reader).with_context(|| format!("reading {url}"))?;
                    *self.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(server);
                    return Ok(value);
                }
                Err(e) => last = anyhow!("{server}: {e}"),
            }
        }
        *self.server.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Err(last)
    }

    pub fn search(&self, q: &Query) -> Result<Results> {
        if let Some((at, r)) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(q)
            && at.elapsed() < CACHE_FOR
        {
            return Ok(r.clone());
        }
        let (order, reverse) = q.sort.params();
        let mut params = vec![
            ("order", order.to_string()),
            ("reverse", reverse.to_string()),
            ("hidebroken", "false".to_string()),
            ("limit", PAGE.to_string()),
            ("offset", (q.page * PAGE).to_string()),
        ];
        let text = q.text.trim().to_string();
        match q.field {
            Field::Name => params.push(("name", text)),
            Field::Tag => {
                params.push(("tag", text.to_lowercase()));
                params.push(("tagExact", "false".into()));
            }
            Field::Country if text.len() == 2 => params.push(("countrycode", text.to_uppercase())),
            Field::Country => params.push(("country", text)),
        }
        let raw: Vec<Raw> = self.get_json("/json/stations/search", &params)?;
        let more = raw.len() == PAGE;
        let stations = raw
            .into_iter()
            .map(Raw::into_station)
            .filter(|s| !s.url.is_empty() && !s.is_somafm())
            .collect();
        let results = Results { stations, more };
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        // one entry per query typed, so let old ones go
        cache.retain(|_, (at, _)| at.elapsed() < CACHE_FOR);
        cache.insert(q.clone(), (Instant::now(), results.clone()));
        drop(cache);
        Ok(results)
    }

    /// Look a station up by its stationuuid, for fresh votes, clicks and check status.
    pub fn by_uuid(&self, uuid: &str) -> Option<Station> {
        if uuid.is_empty() {
            return None;
        }
        let raw: Vec<Raw> = self.get_json(&format!("/json/stations/byuuid/{uuid}"), &[]).ok()?;
        raw.into_iter().next().map(Raw::into_station)
    }

    /// Tell Radio Browser someone tuned in. It counts towards the station's
    /// popularity and is how the API asks clients to behave.
    pub fn click(&self, uuid: &str) {
        if uuid.is_empty() {
            return;
        }
        let _ = self.get_json::<serde_json::Value>(&format!("/json/url/{uuid}"), &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_raw_records() {
        let raw: Raw = serde_json::from_str(
            r#"{"stationuuid":"x","name":" KEXP ","url":"http://a/pls","url_resolved":"https://a/live","tags":"indie, rock,","countrycode":"us","language":"english,spanish","codec":"aac","bitrate":160,"votes":5,"clickcount":9,"lastcheckok":1,"hls":0,"favicon":""}"#,
        )
        .unwrap();
        let s = raw.into_station();
        assert_eq!(s.name, "KEXP");
        assert_eq!(s.url, "https://a/live");
        assert_eq!(s.tags, vec!["indie", "rock"]);
        assert_eq!(s.country_code, "US");
        assert_eq!(s.language, "English, Spanish");
        assert!(s.last_check_ok && !s.favicon && !s.hls);
    }
}
