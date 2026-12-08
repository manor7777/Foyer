//! Remote control: advertises this client as controllable (so the server dashboard shows
//! Pause / Stop / Send message) and listens on Emby's websocket for those commands.

use crate::Client;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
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
        let _ = client.post_capabilities().await;
        crate::log("remote control: connecting");
        let r = session(&client, &on_event).await;
        crate::log(&format!("remote control: disconnected ({})", r.map(|_| "closed".to_string()).unwrap_or_else(|e| e.to_string())));
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

async fn session(client: &Client, on_event: &Arc<dyn Fn(RemoteEvent) + Send + Sync>) -> Result<(), Box<dyn std::error::Error>> {
    let url = client.websocket_url().ok_or("not signed in")?;
    let (ws, _) = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(url)).await.map_err(|_| "connecting timed out")??;
    let (mut tx, mut rx) = ws.split();
    let mut keepalive = tokio::time::interval(Duration::from_secs(30));
    // A connection that silently died (a laptop that slept, a network switch) is noticed by the missing answers to
    // our pings, and reconnected, instead of waiting for the system to give up on it many minutes later.
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            _ = keepalive.tick() => {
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
