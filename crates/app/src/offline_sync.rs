//! Watching with no server: where each video was left is kept on disk and sent when the server is back.

use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Left {
    server: String,
    token: String,
    item: String,
    ticks: i64,
    /// Unix seconds.
    at: i64,
}

static FILE: Mutex<()> = Mutex::new(());

fn path() -> PathBuf {
    data_dir().join("unsent.json")
}

fn read() -> Vec<Left> {
    std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn change(f: impl FnOnce(&mut Vec<Left>)) {
    let _one = FILE.lock().unwrap();
    let mut list = read();
    f(&mut list);
    if let Ok(b) = serde_json::to_vec(&list) {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = foyer_core::write_atomic(&path(), &b);
    }
}

/// A short stand-in for the access token: enough to tell users apart without writing the token here.
fn who(client: &Client) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(client.token().unwrap_or_default()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub fn remember(client: &Client, item: &str, ticks: i64) {
    let left = Left { server: client.base().to_string(), token: who(client), item: item.to_string(), ticks, at: chrono::Utc::now().timestamp() };
    change(|l| {
        l.retain(|x| !(x.server == left.server && x.token == left.token && x.item == left.item));
        l.push(left);
    });
}

/// Played on another device since: that is the newer word.
fn newer_on_server(last_played: Option<&str>, at: i64) -> bool {
    last_played.and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok()).is_some_and(|d| d.timestamp() > at)
}

/// Sends what belongs to the signed-in user; anything that fails stays for next time.
pub fn flush(ctx: &Ctx) {
    let Some((client, uid)) = ctx.session() else { return };
    ctx.rt.spawn(async move {
        let (server, token) = (client.base().to_string(), who(&client));
        for left in read().into_iter().filter(|x| x.server == server && x.token == token) {
            let Ok(item) = client.item(&uid, &left.item).await else { continue };
            let stale = newer_on_server(item.user_data.as_ref().and_then(|u| u.last_played_date.as_deref()), left.at);
            let runtime = item.run_time_ticks.unwrap_or(0);
            let source = item.media_sources.first().map_or(item.id.clone(), |m| m.id.clone());
            let result = if stale {
                Ok(())
            } else if runtime > 0 && left.ticks >= runtime / 10 * 9 {
                client.set_played(&uid, &left.item, true).await
            } else {
                let session = format!("offline-{}", left.at);
                match client.report_start(&left.item, &source, &session, left.ticks, "DirectPlay").await {
                    Ok(()) => client.report_stopped(&left.item, &source, &session, left.ticks, "DirectPlay").await,
                    e => e,
                }
            };
            match result {
                Ok(()) => change(|l| l.retain(|x| *x != left)),
                Err(e) => applog(&format!("offline progress for {} not sent: {e}", left.item)),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_watch_elsewhere_wins() {
        assert!(newer_on_server(Some("2026-01-02T00:00:00.0000000Z"), 0));
        assert!(!newer_on_server(Some("1969-01-01T00:00:00Z"), 0));
        assert!(!newer_on_server(None, 0));
    }
}
