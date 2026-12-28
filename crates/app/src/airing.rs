//! The "Next episode" line on a series' pages (its seasons and episodes too). The schedule is foyer_core::airing's.

use super::*;
use foyer_core::airing::{label, lookup, Schedule};

/// Schedules looked up this session, by server and series.
static KNOWN: Mutex<BTreeMap<String, (Instant, Option<Schedule>)>> = Mutex::new(BTreeMap::new());
const KEEP: Duration = Duration::from_secs(6 * 3600);

fn known(key: &str) -> Option<Option<Schedule>> {
    let g = KNOWN.lock().unwrap();
    let (at, s) = g.get(key)?;
    // Once it has been shown there is another one to look up.
    let shown = matches!(s, Some(Schedule::Next(a)) if a.at.is_some_and(|t| t < chrono::Utc::now()));
    (at.elapsed() < KEEP && !shown).then(|| s.clone())
}

impl Ctx {
    /// Fills in the line for the title whose page is opening. Nothing shows when the schedule isn't known.
    pub fn show_next_air(&self, my: u64, client: &Client, uid: &str, item: &Item) {
        let wanted = self.st.lock().unwrap().cfg.next_air && !OFFLINE.load(Ordering::SeqCst);
        let series = match item.kind.as_str() {
            "Series" => Some(item.id.clone()),
            "Season" | "Episode" => item.series_id.clone().filter(|s| !s.is_empty()),
            _ => None,
        };
        let (Some(series), true) = (series, wanted) else { return };
        let (ctx, client, uid, item) = (self.clone(), client.clone(), uid.to_string(), item.clone());
        self.rt.spawn(async move {
            let key = format!("{uid} {series}");
            let schedule = match known(&key) {
                Some(s) => s,
                None => {
                    let show = if item.kind == "Series" { item } else {
                        match client.item(&uid, &series).await {
                            Ok(i) => i,
                            Err(_) => return,
                        }
                    };
                    let id = |k: &str| show.provider_ids.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str());
                    let http = reqwest::Client::builder().user_agent(concat!("Foyer/", env!("CARGO_PKG_VERSION"))).timeout(Duration::from_secs(10)).build();
                    let Ok(http) = http else { return };
                    match lookup(&http, id("tvdb"), id("imdb"), &show.name, show.production_year).await {
                        Ok(s) => {
                            KNOWN.lock().unwrap().insert(key, (Instant::now(), s.clone()));
                            s
                        }
                        Err(e) => return applog(&format!("next episode: the schedule could not be fetched: {e}")),
                    }
                }
            };
            let Some(s) = schedule else { return };
            let (main, note) = label(&s, chrono::Utc::now(), &chrono::Local);
            ctx.post(my, move |ui| {
                ui.set_next_air(main.into());
                ui.set_next_air_note(note.into());
            });
        });
    }
}
