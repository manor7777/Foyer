//! Live TV recording: the programme sheet's Record / Stop / Cancel and the Recordings page. Only
//! offered to users the server lets manage recordings (Emby and Jellyfin).

use super::*;

fn local_time(s: &Option<String>) -> Option<chrono::DateTime<chrono::Local>> {
    s.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&chrono::Local))
}

/// "BBC One · 29 Nov 20:00 – 21:00"
fn when_and_where(channel: &Option<String>, start: &Option<String>, end: &Option<String>) -> String {
    let when = match (local_time(start), local_time(end)) {
        (Some(a), Some(b)) => Some(format!("{} – {}", a.format("%d %b %H:%M"), b.format("%H:%M"))),
        (Some(a), None) => Some(a.format("%d %b %H:%M").to_string()),
        _ => None,
    };
    [channel.clone(), when].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// 0 recording now, 1 scheduled, 2 series rule, 3 recorded.
fn rows(timers: Vec<emby_api::Timer>, series: Vec<emby_api::SeriesTimer>, done: Vec<Item>) -> Vec<DvrRow> {
    let row = |id: &str, title: &str, detail: String, kind: i32| DvrRow { id: id.into(), title: title.into(), detail: detail.into(), kind };
    let (now, waiting): (Vec<_>, Vec<_>) = timers.into_iter().partition(|t| t.recording_now());
    let mut out: Vec<DvrRow> = now.iter().map(|t| row(&t.id, &t.name, when_and_where(&t.channel_name, &t.start_date, &t.end_date), 0)).collect();
    let mut waiting = waiting;
    waiting.sort_by(|a, b| a.start_date.cmp(&b.start_date));
    out.extend(waiting.iter().map(|t| row(&t.id, &t.name, when_and_where(&t.channel_name, &t.start_date, &t.end_date), 1)));
    out.extend(series.iter().map(|s| {
        let on = if s.record_any_channel { Some("Any channel".to_string()) } else { s.channel_name.clone() };
        row(&s.id, &s.name, on.unwrap_or_default(), 2)
    }));
    out.extend(done.iter().map(|i| {
        let title = match (&i.series_name, &i.episode_title) {
            (Some(s), Some(e)) => format!("{s}: {e}"),
            _ => i.name.clone(),
        };
        row(&i.id, &title, when_and_where(&i.channel_name, &i.start_date, &None), 3)
    }));
    out
}

impl Ctx {
    pub fn show_recordings(&self) {
        let Some((client, uid)) = self.session() else { return };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_page("recordings".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (timers, series, done) = tokio::join!(client.timers(), client.series_timers(), client.recordings(&uid));
            let (timers, series, done) = match (timers, series, done) {
                (Ok(a), Ok(b), Ok(c)) => (a, b, c),
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return ctx.fail(my, e),
            };
            let rows = rows(timers, series, done);
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.global::<DvrUi>().set_rows(ModelRc::new(VecModel::from(rows)));
            });
        });
    }

    /// Makes one change on the server, says how it went and redraws the page it was made from.
    fn dvr_change<F, Fut>(&self, done: &'static str, change: F)
    where
        F: FnOnce(Client) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<(), emby_api::Error>> + Send,
    {
        let Some((client, _)) = self.session() else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let result = change(client).await;
            // The server takes a moment to list a new timer.
            tokio::time::sleep(Duration::from_millis(600)).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                match result {
                    Ok(()) => ctx.show_toast(&ui, done.into()),
                    Err(e) => {
                        applog(&format!("recording change failed: {e}"));
                        ctx.show_toast(&ui, format!("The server refused: {e}"));
                    }
                }
                match ui.get_page().as_str() {
                    "livetv" => ctx.show_guide(),
                    "recordings" => ctx.show_recordings(),
                    _ => {}
                }
            });
        });
    }

    pub fn dvr_record(&self, program_id: String, series: bool) {
        let done = if series { "The series will be recorded." } else { "Recording scheduled." };
        self.dvr_change(done, move |c| async move { c.record(&program_id, series).await });
    }

    pub fn dvr_cancel(&self, timer_id: String, series: bool) {
        let done = if series { "Series recording cancelled." } else { "Recording stopped." };
        self.dvr_change(done, move |c| async move { c.cancel_timer(&timer_id, series).await });
    }

    pub fn dvr_delete(&self, item_id: String) {
        self.dvr_change("Recording deleted.", move |c| async move { c.delete_recording(&item_id).await });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_running_then_scheduled_then_rules_then_recorded() {
        let t = |id: &str, status: &str, start: &str| emby_api::Timer { id: id.into(), status: Some(status.into()), start_date: Some(start.into()), ..Default::default() };
        let out = rows(
            vec![t("later", "New", "2026-12-02T10:00:00Z"), t("live", "InProgress", "2026-12-01T10:00:00Z"), t("soon", "New", "2026-12-01T12:00:00Z")],
            vec![emby_api::SeriesTimer { id: "rule".into(), record_any_channel: true, ..Default::default() }],
            vec![Item { id: "file".into(), ..Default::default() }],
        );
        let order: Vec<(String, i32)> = out.iter().map(|r| (r.id.to_string(), r.kind)).collect();
        assert_eq!(order, [("live".into(), 0), ("soon".into(), 1), ("later".into(), 1), ("rule".into(), 2), ("file".into(), 3)]);
        assert_eq!(out[3].detail.as_str(), "Any channel");
    }
}
