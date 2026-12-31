//! Remote control: advertises this client as controllable (so the server dashboard shows
//! Pause / Stop / Send message) and listens on Emby's websocket for those commands.

use crate::Client;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, Clone)]
pub enum RemoteEvent {
    Pause,
    Unpause,
    PlayPause,
    Stop,
    SeekTicks(i64),
    Rewind,
    FastForward,
    Next,
    Previous,
    SetVolume(i32),
    Mute,
    Unmute,
    ToggleMute,
    Message { header: String, text: String },
    /// Play these items: `mode` says whether now (replacing what plays) or after the current one / at the end of the queue.
    Play { item_ids: Vec<String>, start_ticks: i64, mode: PlayMode },
    /// Emby / Jellyfin stream index of the audio track to switch to.
    SetAudioStream(i32),
    /// Emby / Jellyfin stream index of the subtitle track; -1 turns subtitles off.
    SetSubtitleStream(i32),
    GoHome,
    /// Open an item's page.
    DisplayContent { item_id: String },
    /// Something was added, changed or removed in a library.
    LibraryChanged,
    /// Watched state, position or favourites changed (on this or another device).
    UserDataChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayMode {
    Now,
    Next,
    Last,
}

/// The last few things that happened to the connection, newest last, for Settings > Advanced.
static RECENT: Mutex<Vec<(tokio::time::Instant, String)>> = Mutex::new(Vec::new());

fn note(what: String) {
    crate::log(&format!("remote control: {what}"));
    let mut r = RECENT.lock().unwrap();
    // The same thing over and over says no more than once, with its latest time.
    if r.last().is_some_and(|l| l.1 == what) {
        r.pop();
    }
    r.push((tokio::time::Instant::now(), what));
    let extra = r.len().saturating_sub(6);
    r.drain(..extra);
}

/// What `RECENT` holds, one line each: "12 s ago: connected". Empty before the first connection.
pub fn recent() -> String {
    let ago = |t: u64| if t < 120 { format!("{t} s ago") } else { format!("{} min ago", t / 60) };
    RECENT.lock().unwrap().iter().map(|(at, what)| format!("{}: {what}", ago(at.elapsed().as_secs()))).collect::<Vec<_>>().join("\n")
}

/// What the server makes of this device: whether it offers the buttons, and as what it knows it.
fn verdict(sessions: &[crate::Session], device: &str) -> (bool, String) {
    let own: Vec<_> = sessions.iter().filter(|s| s.device_id.as_deref() == Some(device)).collect();
    if own.is_empty() {
        return (false, "the server does not list this device".into());
    }
    let ok = own.iter().any(|s| s.client.as_deref() == Some(crate::CLIENT_NAME) && s.supports_remote_control);
    let list: Vec<_> = own
        .iter()
        .map(|s| format!("{} on {}: {}", s.client.as_deref().unwrap_or("?"), s.device_name.as_deref().unwrap_or("?"), if s.supports_remote_control { "can be controlled" } else { "can NOT be controlled" }))
        .collect();
    (ok, format!("server says {}", list.join("; ")))
}

/// Runs until the task is aborted; reconnects on failure.
pub async fn run(client: Client, on_event: Arc<dyn Fn(RemoteEvent) + Send + Sync>) {
    loop {
        note("connecting".into());
        let r = session(&client, &on_event).await;
        note(format!("disconnected ({})", r.map(|_| "closed".to_string()).unwrap_or_else(|e| e.to_string())));
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Connects to the first of the server's addresses that answers. A name often has several (IPv6 and IPv4, or one for
/// home and one for outside), and some may lead nowhere from here: each gets a short head start, not all the time.
async fn dial(addresses: Vec<SocketAddr>) -> std::io::Result<TcpStream> {
    if addresses.is_empty() {
        return Err(std::io::Error::other("the server's name has no address"));
    }
    let tries = addresses.into_iter().zip(0u32..).map(|(a, i)| {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(300) * i).await;
            TcpStream::connect(a).await
        })
    });
    let (stream, _) = futures_util::future::select_ok(tries).await?;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

/// Asleep for a while: the timer that ticks every 30 seconds took far longer by the clock.
fn slept(last: SystemTime) -> bool {
    last.elapsed().is_ok_and(|t| t > Duration::from_secs(75))
}

async fn session(client: &Client, on_event: &Arc<dyn Fn(RemoteEvent) + Send + Sync>) -> Result<(), Box<dyn std::error::Error>> {
    let connecting = async {
        let url = client.websocket_url(&client.reached_base().await).ok_or("not signed in")?;
        let to = reqwest::Url::parse(&url)?;
        let host = to.host_str().ok_or("the server's address has no name")?.trim_matches(['[', ']']).to_string();
        let port = to.port_or_known_default().unwrap_or(443);
        let addresses = tokio::net::lookup_host((host.as_str(), port)).await?.collect();
        let stream = dial(addresses).await?;
        Ok::<_, Box<dyn std::error::Error>>(tokio_tungstenite::client_async_tls(url, stream).await?.0)
    };
    let ws = tokio::time::timeout(Duration::from_secs(15), connecting).await.map_err(|_| "connecting timed out")??;
    note("connected".into());
    let (mut tx, mut rx) = ws.split();
    let mut keepalive = tokio::time::interval(Duration::from_secs(30));
    // A connection that silently died (a laptop that slept, a network switch) is noticed by the missing answers to
    // our pings, and reconnected, instead of waiting for the system to give up on it many minutes later.
    let mut heard = tokio::time::Instant::now();
    let mut ticked = SystemTime::now();
    // The server offers the buttons once it has both this connection and what Foyer can do, so keep at it until it has.
    let mut announced = false;
    // Ticks until the next look at what the server makes of this device.
    let mut look_in = 0u32;
    loop {
        tokio::select! {
            _ = keepalive.tick() => {
                // A phone or laptop that slept has most likely lost the connection, and its timers stood still.
                if slept(std::mem::replace(&mut ticked, SystemTime::now())) {
                    return Err("reconnecting after sleep".into());
                }
                if !announced {
                    match tokio::time::timeout(Duration::from_secs(15), client.post_capabilities()).await {
                        Ok(Ok(())) => announced = true,
                        Ok(Err(e)) => note(format!("the server did not take what Foyer can do ({e})")),
                        Err(_) => note("the server did not take what Foyer can do in time".into()),
                    }
                }
                if look_in > 0 {
                    look_in -= 1;
                } else if announced {
                    match tokio::time::timeout(Duration::from_secs(15), client.own_sessions()).await {
                        Ok(Ok(s)) => {
                            let (ok, text) = verdict(&s, &client.device_id);
                            note(text);
                            // Not offered: say again what Foyer can do, and look again next time.
                            (announced, look_in) = (ok, if ok { 10 } else { 0 });
                        }
                        Ok(Err(e)) => note(format!("could not ask the server about this device ({e})")),
                        Err(_) => note("could not ask the server about this device in time".into()),
                    }
                }
                if heard.elapsed() > Duration::from_secs(95) {
                    return Err("no answer from the server".into());
                }
                tx.send(Message::Text(r#"{"MessageType":"KeepAlive"}"#.into())).await?;
                tx.send(Message::Ping(Vec::new().into())).await?;
            }
            msg = rx.next() => {
                let Some(msg) = msg else { return Ok(()) };
                heard = tokio::time::Instant::now();
                match msg? {
                    Message::Text(t) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&t) {
                            if v["MessageType"] == "ForceKeepAlive" {
                                tx.send(Message::Text(r#"{"MessageType":"KeepAlive"}"#.into())).await?;
                            } else if let Some(ev) = parse(&v) {
                                crate::log(&format!("remote command: {ev:?}"));
                                on_event(ev);
                            }
                        }
                    }
                    Message::Close(_) => return Ok(()),
                    _ => {}
                }
            }
        }
    }
}

/// A stream index sent as a string or a number.
fn index_arg(v: &Value) -> Option<i32> {
    match v {
        Value::String(s) => s.trim().parse().ok(),
        Value::Number(n) => n.as_i64().map(|n| n as i32),
        _ => None,
    }
}

fn id_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn parse(v: &Value) -> Option<RemoteEvent> {
    let data = &v["Data"];
    match v["MessageType"].as_str()? {
        "Playstate" => Some(match data["Command"].as_str()? {
            "Pause" => RemoteEvent::Pause,
            "Unpause" => RemoteEvent::Unpause,
            "PlayPause" => RemoteEvent::PlayPause,
            "Stop" => RemoteEvent::Stop,
            "Seek" => RemoteEvent::SeekTicks(data["SeekPositionTicks"].as_i64()?),
            "Rewind" => RemoteEvent::Rewind,
            "FastForward" => RemoteEvent::FastForward,
            "NextTrack" => RemoteEvent::Next,
            "PreviousTrack" => RemoteEvent::Previous,
            _ => return None,
        }),
        "GeneralCommand" => {
            let args = &data["Arguments"];
            Some(match data["Name"].as_str()? {
                "DisplayMessage" => RemoteEvent::Message {
                    header: args["Header"].as_str().unwrap_or("").to_string(),
                    text: args["Text"].as_str().unwrap_or("").to_string(),
                },
                "SetVolume" => RemoteEvent::SetVolume(args["Volume"].as_str()?.parse().ok()?),
                "Mute" => RemoteEvent::Mute,
                "Unmute" => RemoteEvent::Unmute,
                "ToggleMute" => RemoteEvent::ToggleMute,
                "SetAudioStreamIndex" => RemoteEvent::SetAudioStream(index_arg(&args["Index"])?),
                "SetSubtitleStreamIndex" => RemoteEvent::SetSubtitleStream(index_arg(&args["Index"])?),
                "GoHome" => RemoteEvent::GoHome,
                "DisplayContent" => RemoteEvent::DisplayContent { item_id: id_of(&args["ItemId"])? },
                _ => return None,
            })
        }
        "Play" => {
            let item_ids: Vec<String> = data["ItemIds"].as_array()?.iter().filter_map(id_of).collect();
            if item_ids.is_empty() {
                return None;
            }
            let mode = match data["PlayCommand"].as_str().unwrap_or("PlayNow") {
                "PlayNext" => PlayMode::Next,
                "PlayLast" => PlayMode::Last,
                _ => PlayMode::Now,
            };
            Some(RemoteEvent::Play { item_ids, start_ticks: data["StartPositionTicks"].as_i64().unwrap_or(0), mode })
        }
        "LibraryChanged" => Some(RemoteEvent::LibraryChanged),
        "UserDataChanged" => Some(RemoteEvent::UserDataChanged),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server that answers on its second address only: the first must not hold up the connection.
    #[tokio::test(flavor = "current_thread")]
    async fn an_address_that_leads_nowhere_is_passed_over() {
        let works = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        // Reserved for documentation: nothing ever answers there.
        let nowhere = "192.0.2.1:9".parse().unwrap();
        let there = works.local_addr().unwrap();
        let got = tokio::time::timeout(Duration::from_secs(5), dial(vec![nowhere, there])).await.expect("in time").unwrap();
        assert_eq!(got.peer_addr().unwrap(), there);
        assert!(dial(vec![]).await.is_err());
    }

    /// Answers each connection with `reply`, as a small web server would.
    async fn answering(reply: String) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let _ = s.read(&mut [0u8; 4096]).await;
                let _ = s.write_all(reply.as_bytes()).await;
            }
        });
        at
    }

    /// Caddy sends http:// on to https:// in an HTTP/1.0 answer, which the WebSocket gave up on: no buttons.
    #[tokio::test(flavor = "current_thread")]
    async fn the_connection_goes_where_the_server_sends_requests() {
        let real = answering("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".into()).await;
        let old = answering(format!("HTTP/1.0 308 Permanent Redirect\r\nLocation: {real}/emby/System/Info/Public\r\nContent-Length: 0\r\n\r\n")).await;
        let client = |at: &str| Client::new(at, "me").with_token("t");
        assert_eq!(client(&old).reached_base().await, real);
        assert_eq!(client(&real).reached_base().await, real);
        // Nothing there, or already https: as it was saved.
        for at in ["http://127.0.0.1:1", "https://127.0.0.1:1"] {
            assert_eq!(client(at).reached_base().await, at);
        }
        assert_eq!(client("http://nas").websocket_url("https://nas:8096").unwrap(), "wss://nas:8096/embywebsocket?api_key=t&deviceId=me");
    }

    #[test]
    fn reads_what_the_server_makes_of_this_device() {
        let s = |device: &str, client: &str, ok: bool| crate::Session { device_id: Some(device.into()), client: Some(client.into()), device_name: Some("Phone".into()), supports_remote_control: ok, ..Default::default() };
        assert!(verdict(&[s("me", crate::CLIENT_NAME, true)], "me").0);
        assert!(!verdict(&[s("other", crate::CLIENT_NAME, true)], "me").0, "another device's buttons are not ours");
        // Signed in under another name: the connection belongs to that one, and playback to ours.
        let (ok, text) = verdict(&[s("me", crate::CLIENT_NAME, false), s("me", "Foyer", true)], "me");
        assert!(!ok && text.contains("Foyer on Phone: can be controlled"), "{text}");
    }

    #[test]
    fn notices_a_sleep_but_not_a_clock_set_back() {
        let now = SystemTime::now();
        assert!(!slept(now - Duration::from_secs(31)));
        assert!(slept(now - Duration::from_secs(600)));
        assert!(!slept(now + Duration::from_secs(600)));
    }

    #[test]
    fn parses_new_commands() {
        let v: Value = serde_json::from_str(r#"{"MessageType":"GeneralCommand","Data":{"Name":"SetSubtitleStreamIndex","Arguments":{"Index":"-1"}}}"#).unwrap();
        assert!(matches!(parse(&v), Some(RemoteEvent::SetSubtitleStream(-1))));
        let v: Value = serde_json::from_str(r#"{"MessageType":"GeneralCommand","Data":{"Name":"SetAudioStreamIndex","Arguments":{"Index":2}}}"#).unwrap();
        assert!(matches!(parse(&v), Some(RemoteEvent::SetAudioStream(2))));
        let v: Value = serde_json::from_str(r#"{"MessageType":"Play","Data":{"ItemIds":["a",7],"PlayCommand":"PlayLast"}}"#).unwrap();
        match parse(&v) {
            Some(RemoteEvent::Play { item_ids, mode, .. }) => {
                assert_eq!(item_ids, vec!["a".to_string(), "7".to_string()]);
                assert_eq!(mode, PlayMode::Last);
            }
            other => panic!("{other:?}"),
        }
        let v: Value = serde_json::from_str(r#"{"MessageType":"UserDataChanged","Data":{}}"#).unwrap();
        assert!(matches!(parse(&v), Some(RemoteEvent::UserDataChanged)));
    }
}
