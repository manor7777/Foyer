//! Remote control: advertises this client as controllable (so the server dashboard shows
//! Pause / Stop / Send message) and listens on Emby's websocket for those commands.

use crate::Client;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::Arc;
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

/// Runs until the task is aborted; reconnects on failure.
pub async fn run(client: Client, on_event: Arc<dyn Fn(RemoteEvent) + Send + Sync>) {
    loop {
        crate::log("remote control: connecting");
        let r = session(&client, &on_event).await;
        crate::log(&format!("remote control: disconnected ({})", r.map(|_| "closed".to_string()).unwrap_or_else(|e| e.to_string())));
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
    let url = client.websocket_url().ok_or("not signed in")?;
    let to = reqwest::Url::parse(&url)?;
    let host = to.host_str().ok_or("the server's address has no name")?.trim_matches(['[', ']']).to_string();
    let port = to.port_or_known_default().unwrap_or(443);
    let connecting = async {
        let addresses = tokio::net::lookup_host((host, port)).await?.collect();
        let stream = dial(addresses).await?;
        Ok::<_, Box<dyn std::error::Error>>(tokio_tungstenite::client_async_tls(url, stream).await?.0)
    };
    let ws = tokio::time::timeout(Duration::from_secs(15), connecting).await.map_err(|_| "connecting timed out")??;
    crate::log("remote control: connected");
    let (mut tx, mut rx) = ws.split();
    let mut keepalive = tokio::time::interval(Duration::from_secs(30));
    // A connection that silently died (a laptop that slept, a network switch) is noticed by the missing answers to
    // our pings, and reconnected, instead of waiting for the system to give up on it many minutes later.
    let mut heard = tokio::time::Instant::now();
    let mut ticked = SystemTime::now();
    // The server offers the buttons once it has both this connection and what Foyer can do, so keep at it until it has.
    let mut announced = false;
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
                        Ok(Err(e)) => crate::log(&format!("remote control: the server did not take what Foyer can do ({e})")),
                        Err(_) => crate::log("remote control: the server did not take what Foyer can do in time"),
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
