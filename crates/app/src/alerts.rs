//! The Manage alerts page: every title that can alert you (followed, requested, chosen or searched
//! for), each with its own setting, singly or several at once.

use super::*;
use foyer_core::alerts::{Alert, TitleRule};
use seerr_api as sr;
use std::collections::HashSet;

/// One title on the page.
#[derive(Clone, Default)]
pub struct Entry {
    tv: bool,
    /// 0 when it isn't a request.
    tmdb: i64,
    /// Library item id; empty when it hasn't arrived yet.
    item: String,
    name: String,
    requested: bool,
    /// Who asked for it, when it wasn't you.
    by: String,
}

impl Entry {
    fn key(&self) -> String {
        if self.item.is_empty() {
            format!("tmdb:{}:{}", self.tv, self.tmdb)
        } else {
            self.item.clone()
        }
    }

    fn same(&self, other: &Entry) -> bool {
        (self.tmdb > 0 && self.tmdb == other.tmdb && self.tv == other.tv) || (!self.item.is_empty() && self.item == other.item)
    }
}

#[derive(Default)]
pub struct PageState {
    entries: Vec<Entry>,
    /// Titles the server found for the search that aren't in `entries`.
    results: Vec<Entry>,
    query: String,
    /// 0 all, 1 following, 2 requested, 3 muted.
    filter: i32,
    picked: HashSet<String>,
}

const MAX_ROWS: usize = 150;

/// The choices a title offers: only the ones Foyer can act on for it.
fn choices(e: &Entry) -> &'static [(&'static str, Option<Alert>)] {
    match (e.tmdb > 0, e.tv) {
        (true, true) => &[("Every episode", Some(Alert::Every)), ("Once, when it starts", Some(Alert::Once)), ("Season complete", Some(Alert::Season)), ("Never", Some(Alert::Never))],
        (true, false) => &[("When it arrives", Some(Alert::Once)), ("Never", Some(Alert::Never))],
        (false, true) => &[("Not set", None), ("Every episode", Some(Alert::Every)), ("Never", Some(Alert::Never))],
        (false, false) => &[("Not set", None), ("Never", Some(Alert::Never))],
    }
}

/// What a title is set to now: following it, its own choice, or the default for requests.
fn effective(cfg: &Config, e: &Entry) -> Option<Alert> {
    if e.tv && cfg.followed.iter().any(|f| f.id == e.item) {
        return Some(Alert::Every);
    }
    let own = cfg.title_rules.iter().find(|r| r.is(e.tv, e.tmdb, &e.item)).map(|r| r.alert);
    let alert = own.or_else(|| (e.tmdb > 0).then(|| cfg.request_default(e.tv)));
    // A movie only arrives once.
    alert.map(|a| if !e.tv && a != Alert::Never { Alert::Once } else { a })
}

/// What a bulk choice means for one title; `None` when that title can't be set to it.
/// 0 every episode, 1 once, 2 season complete, 3 never, 4 back to the default.
fn bulk_choice(e: &Entry, pick: i32) -> Option<Option<Alert>> {
    let wanted = match pick {
        0 => Some(Alert::Every),
        1 => Some(Alert::Once),
        2 => Some(Alert::Season),
        3 => Some(Alert::Never),
        _ => return Some(None),
    };
    let wanted = if !e.tv && e.tmdb > 0 && wanted != Some(Alert::Never) { Some(Alert::Once) } else { wanted };
    choices(e).iter().any(|c| c.1 == wanted).then_some(wanted)
}

/// Followed series and chosen titles that `entries` (the requests) don't already cover.
fn add_own(entries: &mut Vec<Entry>, cfg: &Config) {
    let followed = cfg.followed.iter().map(|f| Entry { tv: true, item: f.id.clone(), name: f.name.clone(), ..Default::default() });
    let chosen = cfg.title_rules.iter().map(|r| Entry { tv: r.tv, tmdb: r.tmdb, item: r.item.clone(), name: r.name.clone(), ..Default::default() });
    for e in followed.chain(chosen) {
        if !entries.iter().any(|x| x.same(&e)) {
            entries.push(e);
        }
    }
    entries.sort_by_key(|e| e.name.to_lowercase());
}

fn visible<'a>(page: &'a PageState, cfg: &Config) -> Vec<&'a Entry> {
    let q = page.query.trim().to_lowercase();
    page.entries
        .iter()
        .filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q))
        .filter(|e| match page.filter {
            1 => effective(cfg, e) == Some(Alert::Every),
            2 => e.requested,
            3 => effective(cfg, e) == Some(Alert::Never),
            _ => true,
        })
        .chain(page.results.iter().filter(|_| !q.is_empty() && page.filter == 0))
        .collect()
}

fn row(page: &PageState, cfg: &Config, e: &Entry) -> AlertRow {
    let kind = if e.tv { "Series" } else { "Movie" };
    let detail = match (e.requested, e.by.is_empty()) {
        (true, true) => format!("{kind} · you requested it"),
        (true, false) => format!("{kind} · requested by {}", e.by),
        _ if e.item.is_empty() => format!("{kind} · not in the library yet"),
        _ => kind.to_string(),
    };
    let options = choices(e);
    let now = effective(cfg, e);
    AlertRow {
        key: e.key().into(),
        name: e.name.clone().into(),
        detail: detail.into(),
        choices: ModelRc::new(VecModel::from(options.iter().map(|c| SharedString::from(c.0)).collect::<Vec<_>>())),
        choice: options.iter().position(|c| c.1 == now).unwrap_or(0) as i32,
        picked: page.picked.contains(&e.key()),
    }
}

impl Ctx {
    /// Redraws the page's list and switches from the current state. UI thread.
    fn render_alerts(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let page = ui.global::<AlertsUi>();
        let s = self.st.lock().unwrap();
        let shown = visible(&s.alerts, &s.cfg);
        page.set_hidden(shown.len().saturating_sub(MAX_ROWS) as i32);
        page.set_picked(s.alerts.picked.len() as i32);
        page.set_filter(s.alerts.filter);
        page.set_series_default(match s.cfg.request_alert {
            Alert::Once => 1,
            Alert::Season => 2,
            _ => 0,
        });
        page.set_others(s.cfg.notify_others);
        page.set_rows(ModelRc::new(VecModel::from(shown.into_iter().take(MAX_ROWS).map(|e| row(&s.alerts, &s.cfg, e)).collect::<Vec<_>>())));
    }

    pub fn show_manage_alerts(&self) {
        let my = self.begin();
        let Some(ui) = self.ui.upgrade() else { return };
        // The page shares the settings rows, which hide themselves while a settings search is typed.
        ui.global::<SettingsUi>().set_query("".into());
        let page = ui.global::<AlertsUi>();
        page.set_query("".into());
        page.set_selecting(false);
        {
            let mut s = self.st.lock().unwrap();
            let mut state = PageState::default();
            add_own(&mut state.entries, &s.cfg);
            s.alerts = state;
        }
        let seerr = self.sr_session();
        page.set_can_others(seerr.as_ref().is_some_and(|(_, u)| u.has(sr::perm::MANAGE_REQUESTS | sr::perm::REQUEST_VIEW)));
        self.render_alerts();
        ui.set_page("manage-alerts".into());
        self.load_alert_requests(my);
    }

    /// Adds the requests (yours, or everyone's) to the page.
    fn load_alert_requests(&self, my: u64) {
        let seerr_on = self.st.lock().unwrap().cfg.seerr_enabled;
        let (true, Some((seerr, user)), Some((client, uid))) = (seerr_on, self.sr_session(), self.session()) else {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_busy(false);
            }
            return;
        };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let others = ctx.st.lock().unwrap().cfg.notify_others;
            let reqs = match seerr.requests("all", seerr::WATCHED_REQUESTS, 0, (!others).then_some(user.id)).await {
                Ok((list, _)) => list,
                Err(e) => return ctx.sr_error(my, e),
            };
            let mut found: Vec<Entry> = Vec::new();
            for r in reqs.iter().filter(|r| r.status != sr::status::REQ_DECLINED) {
                let mine = r.requested_by.as_ref().is_none_or(|u| u.id == user.id);
                let Some((kind, tmdb)) = r.media.as_ref().and_then(|m| Some((m.media_type.clone(), m.tmdb_id?))) else { continue };
                if !mine && !others {
                    continue;
                }
                let by = if mine { String::new() } else { r.requested_by.as_ref().map(|u| u.name()).unwrap_or_default() };
                let tv = kind == "tv";
                match found.iter_mut().find(|e| e.tv == tv && e.tmdb == tmdb) {
                    // Yours wins: it is "your" title even if someone else asked first.
                    Some(e) if mine => e.by.clear(),
                    Some(_) => {}
                    None => found.push(Entry { tv, tmdb, requested: true, by, ..Default::default() }),
                }
            }
            let kind = |tv: bool| if tv { "tv" } else { "movie" };
            ctx.sr_fill_titles(&seerr, found.iter().map(|e| (kind(e.tv).to_string(), e.tmdb)).collect()).await;
            // Which of them are in the library, a few at a time.
            for batch in found.chunks_mut(12) {
                let looks: Vec<_> = batch
                    .iter()
                    .map(|e| {
                        let (client, uid, tmdb, kind) = (client.clone(), uid.clone(), e.tmdb, kind(e.tv));
                        tokio::spawn(async move { client.find_by_tmdb(&uid, kind, tmdb).await })
                    })
                    .collect();
                for (e, look) in batch.iter_mut().zip(looks) {
                    e.item = look.await.ok().flatten().unwrap_or_default();
                }
            }
            {
                let mut s = ctx.st.lock().unwrap();
                for e in &mut found {
                    e.name = s.sr.titles.get(&(kind(e.tv).to_string(), e.tmdb)).map(|t| t.title.clone()).unwrap_or_else(|| format!("#{}", e.tmdb));
                }
                add_own(&mut found, &s.cfg);
                s.alerts.entries = found;
            }
            let ctx2 = ctx.clone();
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ctx2.render_alerts();
            });
        });
    }

    pub fn alerts_search(&self, query: String) {
        static LATEST: AtomicU64 = AtomicU64::new(0);
        let n = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut s = self.st.lock().unwrap();
            s.alerts.query = query.clone();
            s.alerts.results.clear();
            // Searching looks everywhere.
            s.alerts.filter = 0;
        }
        self.render_alerts();
        let (Some((client, uid)), false) = (self.session(), query.trim().is_empty()) else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(350)).await;
            if LATEST.load(Ordering::SeqCst) != n {
                return;
            }
            let Ok(items) = client.search(&uid, query.trim()).await else { return };
            let _ = slint::invoke_from_event_loop(move || {
                if LATEST.load(Ordering::SeqCst) != n {
                    return;
                }
                {
                    let mut s = ctx.st.lock().unwrap();
                    let found: Vec<Entry> = items
                        .iter()
                        .filter(|i| matches!(i.kind.as_str(), "Series" | "Movie"))
                        .map(|i| Entry { tv: i.kind == "Series", item: i.id.clone(), name: i.name.clone(), ..Default::default() })
                        .filter(|e| !s.alerts.entries.iter().any(|x| x.same(e)))
                        .collect();
                    s.alerts.results = found;
                }
                ctx.render_alerts();
            });
        });
    }

    fn alert_entry(&self, key: &str) -> Option<Entry> {
        let s = self.st.lock().unwrap();
        s.alerts.entries.iter().chain(&s.alerts.results).find(|e| e.key() == key).cloned()
    }

    /// Sets one title: "every episode" of a series in the library is following it, anything else is
    /// remembered as the title's own choice (`None` forgets it).
    fn set_title_alert(&self, e: &Entry, alert: Option<Alert>) {
        let follow = e.tv && !e.item.is_empty() && alert == Some(Alert::Every);
        if e.tv && !e.item.is_empty() {
            self.set_following(&e.item, &e.name, follow);
        }
        self.update_cfg(|c| {
            c.title_rules.retain(|r| !r.is(e.tv, e.tmdb, &e.item));
            if let (Some(alert), false) = (alert, follow) {
                c.title_rules.push(TitleRule { tv: e.tv, tmdb: e.tmdb, item: e.item.clone(), name: e.name.clone(), alert });
            }
        });
        // A search result that now has a setting stays on the page after the search is cleared.
        let mut s = self.st.lock().unwrap();
        if let Some(i) = s.alerts.results.iter().position(|x| x.same(e)) {
            let found = s.alerts.results.remove(i);
            s.alerts.entries.push(found);
            s.alerts.entries.sort_by_key(|e| e.name.to_lowercase());
        }
    }

    pub fn alerts_choose(&self, key: &str, index: i32) {
        let Some(e) = self.alert_entry(key) else { return };
        if let Some(c) = choices(&e).get(index.max(0) as usize) {
            // The list isn't rebuilt, so a TV remote stays on the control it just changed.
            self.set_title_alert(&e, c.1);
        }
    }

    pub fn alerts_pick(&self, key: &str, on: bool) {
        let mut s = self.st.lock().unwrap();
        if on {
            s.alerts.picked.insert(key.to_string());
        } else {
            s.alerts.picked.remove(key);
        }
        let n = s.alerts.picked.len() as i32;
        drop(s);
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<AlertsUi>().set_picked(n);
        }
    }

    /// Selects everything listed, or nothing.
    pub fn alerts_pick_all(&self, on: bool) {
        {
            let mut s = self.st.lock().unwrap();
            let keys: HashSet<String> = if on { visible(&s.alerts, &s.cfg).into_iter().take(MAX_ROWS).map(Entry::key).collect() } else { HashSet::new() };
            s.alerts.picked = keys;
        }
        self.render_alerts();
    }

    pub fn alerts_apply(&self, pick: i32) {
        let keys: Vec<String> = self.st.lock().unwrap().alerts.picked.drain().collect();
        let (mut done, mut cannot) = (0, 0);
        for key in keys {
            let Some(e) = self.alert_entry(&key) else { continue };
            match bulk_choice(&e, pick) {
                Some(alert) => {
                    self.set_title_alert(&e, alert);
                    done += 1;
                }
                None => cannot += 1,
            }
        }
        self.render_alerts();
        let Some(ui) = self.ui.upgrade() else { return };
        let skipped = if cannot > 0 { format!(" {cannot} can't be set to that.") } else { String::new() };
        self.show_toast(&ui, format!("Changed {done}.{skipped}"));
    }

    pub fn alerts_filter(&self, filter: i32) {
        self.st.lock().unwrap().alerts.filter = filter;
        self.render_alerts();
    }

    pub fn alerts_series_default(&self, index: i32) {
        let alert = match index {
            1 => Alert::Once,
            2 => Alert::Season,
            _ => Alert::Never,
        };
        self.update_cfg(|c| c.request_alert = alert);
        self.render_alerts();
    }

    pub fn alerts_include_others(&self, on: bool) {
        self.update_cfg(|c| c.notify_others = on);
        self.show_manage_alerts();
    }

    /// No requested title alerts, now or later; followed series are left alone.
    pub fn alerts_mute_requests(&self) {
        self.update_cfg(|c| {
            c.request_alert = Alert::Never;
            c.notify_movies = false;
            c.title_rules.retain(|r| r.tmdb == 0);
        });
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_notify_movies(false);
        self.render_alerts();
        self.show_toast(&ui, "Requests are muted.".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_offers_and_shows_only_what_works_for_it() {
        let mut cfg = Config::default();
        let request = Entry { tv: true, tmdb: 5, requested: true, ..Default::default() };
        let movie = Entry { tmdb: 6, requested: true, ..Default::default() };
        let library = Entry { tv: true, item: "9".into(), ..Default::default() };
        assert_eq!(effective(&cfg, &request), Some(Alert::Never));
        assert_eq!(effective(&cfg, &movie), Some(Alert::Once));
        assert_eq!(effective(&cfg, &library), None);
        cfg.followed.push(foyer_core::Follow { id: "9".into(), ..Default::default() });
        assert_eq!(effective(&cfg, &library), Some(Alert::Every));
        // In bulk: a series that wasn't requested can't wait for a season, a movie arrives once.
        assert_eq!(bulk_choice(&library, 2), None);
        assert_eq!(bulk_choice(&movie, 0), Some(Some(Alert::Once)));
        assert_eq!(bulk_choice(&request, 4), Some(None));
        // Followed series already covered by a request aren't listed twice.
        let mut entries = vec![Entry { item: "9".into(), ..request.clone() }];
        add_own(&mut entries, &cfg);
        assert_eq!(entries.len(), 1);
    }
}
