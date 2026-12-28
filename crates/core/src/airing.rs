//! When the next episode of a series is shown, for the line on its pages.
//!
//! Media servers and TMDB only know a day, without a time or a country, so an American show can look a day off from
//! Europe. TVmaze (tvmaze.com, free, CC BY-SA: it has to be credited) knows the exact moment and the country.

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use reqwest::{Client, StatusCode};
use serde::Deserialize;

const API: &str = "https://api.tvmaze.com";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Airing {
    /// "S2:E4".
    pub tag: String,
    /// The day in the country it is shown in first.
    pub day: NaiveDate,
    /// The exact moment. None when only the day is known (most streaming services).
    pub at: Option<DateTime<Utc>>,
    /// Empty: released everywhere at once.
    pub country: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Schedule {
    Next(Airing),
    /// Still being made, with no date for the next episode yet.
    Unannounced,
    Ended,
}

#[derive(Deserialize)]
struct Show {
    id: u64,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    premiered: Option<String>,
    network: Option<Channel>,
    #[serde(rename = "webChannel")]
    web_channel: Option<Channel>,
    #[serde(rename = "_embedded")]
    embedded: Option<Embedded>,
}

#[derive(Deserialize)]
struct Channel {
    country: Option<Country>,
}

#[derive(Deserialize)]
struct Country {
    name: String,
}

#[derive(Deserialize)]
struct Embedded {
    nextepisode: Option<Episode>,
}

#[derive(Deserialize)]
struct Episode {
    season: Option<i32>,
    number: Option<i32>,
    airdate: Option<String>,
    airtime: Option<String>,
    airstamp: Option<String>,
}

impl Show {
    fn schedule(self) -> Option<Schedule> {
        let country = self.network.or(self.web_channel).and_then(|c| c.country).map(|c| c.name).unwrap_or_default();
        if let Some(e) = self.embedded.and_then(|e| e.nextepisode) {
            let day = NaiveDate::parse_from_str(e.airdate.as_deref()?, "%Y-%m-%d").ok()?;
            // Without a time the stamp is only a placeholder (noon).
            let timed = e.airtime.as_deref().is_some_and(|t| !t.is_empty());
            let at = e.airstamp.as_deref().filter(|_| timed).and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Utc));
            let tag = match (e.season, e.number) {
                (Some(s), Some(n)) => format!("S{s}:E{n}"),
                (_, None) => "special".into(),
                (None, Some(n)) => format!("E{n}"),
            };
            return Some(Schedule::Next(Airing { tag, day, at, country }));
        }
        match self.status.as_deref()? {
            "Ended" => Some(Schedule::Ended),
            "Running" | "To Be Determined" | "In Development" => Some(Schedule::Unannounced),
            _ => None,
        }
    }
}

async fn get(http: &Client, path: &str, query: &[(&str, &str)]) -> Result<Option<Show>, String> {
    let r = http.get(format!("{API}{path}")).query(query).send().await.map_err(|e| e.without_url().to_string())?;
    if r.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let text = r.error_for_status().map_err(|e| e.without_url().to_string())?.text().await.map_err(|e| e.without_url().to_string())?;
    serde_json::from_str(&text).map(Some).map_err(|e| e.to_string())
}

/// The series' schedule, found by its TheTVDB or IMDb id, else by its name (only if the year matches too: many series
/// share a name). None: TVmaze doesn't know it.
pub async fn lookup(http: &Client, tvdb: Option<&str>, imdb: Option<&str>, name: &str, year: Option<i32>) -> Result<Option<Schedule>, String> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let ids = [("thetvdb", tvdb.filter(|s| digits(s))), ("imdb", imdb.filter(|s| s.strip_prefix("tt").is_some_and(digits)))];
    for (key, id) in ids {
        let Some(id) = id else { continue };
        if let Some(found) = get(http, "/lookup/shows", &[(key, id)]).await? {
            let show = get(http, &format!("/shows/{}", found.id), &[("embed", "nextepisode")]).await?;
            return Ok(show.and_then(Show::schedule));
        }
    }
    let Some(year) = year.filter(|_| !name.trim().is_empty()) else { return Ok(None) };
    let show = get(http, "/singlesearch/shows", &[("q", name), ("embed", "nextepisode")]).await?;
    Ok(show.filter(|s| s.premiered.as_deref().and_then(|p| p.get(..4)) == Some(year.to_string().as_str())).and_then(Show::schedule))
}

fn in_country(name: &str) -> String {
    let the = matches!(name, "United States" | "United Kingdom" | "Netherlands" | "Philippines" | "Czech Republic" | "United Arab Emirates" | "Russian Federation");
    format!("in {}{name}", if the { "the " } else { "" })
}

/// What to show: the main line, and a smaller one under it. `zone` is the viewer's time zone.
pub fn label<Tz: TimeZone>(s: &Schedule, now: DateTime<Utc>, zone: &Tz) -> (String, String) {
    let a = match s {
        Schedule::Ended => return ("This series has ended".into(), "Schedule from TVmaze".into()),
        Schedule::Unannounced => return ("Next episode: no date announced yet".into(), "Schedule from TVmaze".into()),
        Schedule::Next(a) => a,
    };
    let today = now.with_timezone(zone).date_naive();
    let local = a.at.map(|t| t.with_timezone(zone).naive_local());
    let day = local.map_or(a.day, |t| t.date());
    let date = |d: NaiveDate| d.format(if d.year() == today.year() || (d - today).num_days().abs() < 180 { "%a %-d %b" } else { "%a %-d %b %Y" }).to_string();
    let away = match (day - today).num_days() {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        n if n > 1 => format!("in {n} days"),
        _ => String::new(),
    };
    let time = local.map(|t| t.format(" at %H:%M").to_string()).unwrap_or_default();
    let mut main = format!("Next episode ({}): {}{time}", a.tag, date(day));
    if !away.is_empty() {
        main += &format!(", {away}");
    }
    let mut note = match (a.at.is_some(), a.country.is_empty()) {
        (true, false) if day != a.day => format!("Your time. Airs {} {}", date(a.day), in_country(&a.country)),
        (true, false) => format!("Your time. First shown {}", in_country(&a.country)),
        (true, true) => "Your time".into(),
        // Only the day is known, so it can't be converted: say whose day it is.
        (false, false) => format!("Date {}, time not announced", in_country(&a.country)),
        (false, true) => "Release date, time not announced".into(),
    };
    note += ". Schedule from TVmaze";
    (main, note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn show(json: &str) -> Option<Schedule> {
        serde_json::from_str::<Show>(json).unwrap().schedule()
    }

    const US: &str = r#"{"id":1,"status":"Running","premiered":"2025-01-05","network":{"name":"HBO","country":{"name":"United States","code":"US","timezone":"America/New_York"}},"webChannel":null,"_embedded":{"nextepisode":{"season":2,"number":4,"name":"x","airdate":"2027-01-04","airtime":"21:00","airstamp":"2027-01-05T02:00:00+00:00"}}}"#;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn an_american_evening_is_the_next_morning_in_britain() {
        let s = show(US).unwrap();
        let (main, note) = label(&s, at("2027-01-02T12:00:00Z"), &Utc);
        assert_eq!(main, "Next episode (S2:E4): Tue 5 Jan at 02:00, in 3 days");
        assert_eq!(note, "Your time. Airs Mon 4 Jan in the United States. Schedule from TVmaze");
        // In New York itself it is the same day.
        let (main, note) = label(&s, at("2027-01-04T15:00:00Z"), &FixedOffset::west_opt(5 * 3600).unwrap());
        assert_eq!(main, "Next episode (S2:E4): Mon 4 Jan at 21:00, today");
        assert_eq!(note, "Your time. First shown in the United States. Schedule from TVmaze");
        // Australia: "tomorrow" goes by the viewer's calendar.
        let (main, _) = label(&s, at("2027-01-04T01:00:00Z"), &FixedOffset::east_opt(11 * 3600).unwrap());
        assert_eq!(main, "Next episode (S2:E4): Tue 5 Jan at 13:00, tomorrow");
        // The year only when it is a long way off.
        assert!(label(&s, at("2026-12-28T12:00:00Z"), &Utc).0.contains("Tue 5 Jan at"));
        assert!(label(&s, at("2026-03-01T12:00:00Z"), &Utc).0.contains("Tue 5 Jan 2027 at"));
    }

    #[test]
    fn a_day_without_a_time_is_not_converted() {
        let s = show(r#"{"id":1,"status":"Running","network":null,"webChannel":{"country":null},"_embedded":{"nextepisode":{"season":1,"number":null,"airdate":"2027-01-04","airtime":"","airstamp":"2027-01-04T12:00:00+00:00"}}}"#).unwrap();
        let (main, note) = label(&s, at("2027-01-03T23:30:00Z"), &FixedOffset::east_opt(11 * 3600).unwrap());
        assert_eq!(main, "Next episode (special): Mon 4 Jan, today");
        assert_eq!(note, "Release date, time not announced. Schedule from TVmaze");
    }

    #[test]
    fn shows_without_a_next_episode_say_why() {
        assert_eq!(show(r#"{"id":1,"status":"Ended"}"#), Some(Schedule::Ended));
        assert_eq!(show(r#"{"id":1,"status":"Running","_embedded":{}}"#), Some(Schedule::Unannounced));
        assert_eq!(show(r#"{"id":1,"status":null}"#), None);
    }

    /// Against the real service: FOYER_TEST_AIRING="<TheTVDB id>,..." cargo test -p foyer-core airing -- --nocapture
    #[tokio::test]
    async fn real_schedules() {
        let Ok(ids) = std::env::var("FOYER_TEST_AIRING") else { return };
        let http = Client::builder().user_agent("Foyer").build().unwrap();
        for id in ids.split(',') {
            let s = lookup(&http, Some(id), None, "", None).await.unwrap();
            println!("{id}: {s:?}\n    {:?}", s.as_ref().map(|s| label(s, std::time::SystemTime::now().into(), &Utc)));
        }
    }
}
