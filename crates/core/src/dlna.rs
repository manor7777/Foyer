//! DLNA / UPnP "MediaRenderer" sender: finds smart TVs and speakers with SSDP and plays a stream on
//! them with the AVTransport service (SOAP over plain HTTP). Controlled like a Chromecast (`gcast::Cast`).
//! No UI and no OS calls, so it is shared by every build.

use crate::gcast::{Cast, Cmd, Status};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};

const AVT: &str = "urn:schemas-upnp-org:service:AVTransport:1";

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub host: String,
    pub port: u16,
    /// Path of the AVTransport control URL.
    pub control: String,
}

/// (host, port, path) of an http:// URL.
fn split(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("http://")?;
    let (hp, path) = rest.split_once('/').map_or((rest, String::new()), |(h, p)| (h, format!("/{p}")));
    let (h, p) = hp.rsplit_once(':').map_or((hp, 80), |(h, p)| (h, p.parse().unwrap_or(80)));
    Some((h.to_string(), p, if path.is_empty() { "/".into() } else { path }))
}

async fn http(host: &str, port: u16, req: String) -> Result<String, String> {
    let mut s = tokio::time::timeout(Duration::from_secs(4), TcpStream::connect((host, port))).await.map_err(|_| "The device didn't answer")?.map_err(|e| e.to_string())?;
    s.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    tokio::time::timeout(Duration::from_secs(6), s.take(1 << 20).read_to_end(&mut buf)).await.map_err(|_| "The device didn't answer")?.map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    if !text.starts_with("HTTP/1.1 200") && !text.starts_with("HTTP/1.0 200") {
        return Err(text.lines().next().unwrap_or("No answer").to_string());
    }
    Ok(text)
}

fn tag(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let a = xml.find(&open)? + open.len();
    let b = xml[a..].find(&format!("</{name}>"))? + a;
    Some(xml[a..b].trim().to_string())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn unesc(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

async fn describe(location: &str) -> Option<Device> {
    let (host, port, path) = split(location)?;
    let xml = http(&host, port, format!("GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n")).await.ok()?;
    // The AVTransport service's controlURL.
    let at = xml.find(AVT)?;
    let control = tag(&xml[at..], "controlURL")?;
    let control = if control.starts_with("http://") { split(&control)?.2 } else if control.starts_with('/') { control } else { format!("/{control}") };
    let name = tag(&xml, "friendlyName").unwrap_or_else(|| host.clone());
    Some(Device { name, host, port, control })
}

/// Looks for DLNA renderers for `wait`.
pub async fn discover(wait: Duration) -> Vec<Device> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else { return Vec::new() };
    let msg = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {AVT}\r\n\r\n");
    let dest: SocketAddr = "239.255.255.250:1900".parse().unwrap();
    for _ in 0..2 {
        let _ = sock.send_to(msg.as_bytes(), dest).await;
    }
    let mut locations: Vec<String> = Vec::new();
    let end = tokio::time::Instant::now() + wait;
    let mut buf = [0u8; 2048];
    while let Ok(Ok((n, _))) = tokio::time::timeout_at(end, sock.recv_from(&mut buf)).await {
        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
        if let Some(l) = text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("location")).map(|(_, v)| v.trim().to_string())) {
            if !locations.contains(&l) {
                locations.push(l);
            }
        }
    }
    let mut found: Vec<Device> = Vec::new();
    for l in locations {
        if let Some(d) = describe(&l).await {
            if !found.iter().any(|f| f.host == d.host && f.port == d.port) {
                found.push(d);
            }
        }
    }
    found
}

async fn soap(d: &Device, action: &str, args: &str) -> Result<String, String> {
    let body = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{AVT}\"><InstanceID>0</InstanceID>{args}</u:{action}></s:Body></s:Envelope>"
    );
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPACTION: \"{AVT}#{action}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        d.control,
        d.host,
        d.port,
        body.len()
    );
    http(&d.host, d.port, req).await
}

fn hms(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn parse_hms(s: &str) -> f64 {
    s.split(':').filter_map(|p| p.parse::<f64>().ok()).fold(0.0, |a, v| a * 60.0 + v)
}

fn didl(title: &str, url: &str, content_type: &str, image: Option<&str>) -> String {
    let art = image.map(|i| format!("<upnp:albumArtURI>{}</upnp:albumArtURI>", esc(i))).unwrap_or_default();
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\"><item id=\"0\" parentID=\"0\" restricted=\"1\"><dc:title>{}</dc:title><upnp:class>object.item.videoItem</upnp:class>{art}<res protocolInfo=\"http-get:*:{}:*\">{}</res></item></DIDL-Lite>",
        esc(title),
        esc(content_type),
        esc(url)
    )
}

async fn load(d: &Device, url: &str, ct: &str, title: &str, image: Option<&str>, at: f64) -> Result<(), String> {
    let args = format!("<CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>", esc(url), esc(&didl(title, url, ct, image)));
    soap(d, "SetAVTransportURI", &args).await?;
    soap(d, "Play", "<Speed>1</Speed>").await?;
    if at > 1.0 {
        // Many renderers only accept a seek once playing has begun.
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(700)).await;
            if soap(d, "Seek", &format!("<Unit>REL_TIME</Unit><Target>{}</Target>", hms(at))).await.is_ok() {
                break;
            }
        }
    }
    Ok(())
}

/// Starts `url` on the renderer and keeps `Status` up to date until it ends or the `Cast` is dropped.
pub async fn start(dev: &Device, url: String, content_type: &str, title: &str, image: Option<String>, start_secs: f64) -> Result<Cast, String> {
    load(dev, &url, content_type, title, image.as_deref(), start_secs).await?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Cmd>();
    let status = Arc::new(Mutex::new(Status { pos: start_secs, ..Default::default() }));
    let (d, st) = (dev.clone(), status.clone());
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        let mut started = false;
        loop {
            tokio::select! {
                cmd = rx.recv() => {
                    // Dropping the Cast closes the channel: stop the renderer.
                    let Some(cmd) = cmd else { let _ = soap(&d, "Stop", "").await; break };
                    match cmd {
                        Cmd::Play => { let _ = soap(&d, "Play", "<Speed>1</Speed>").await; st.lock().unwrap().paused = false; }
                        Cmd::Pause => { let _ = soap(&d, "Pause", "").await; st.lock().unwrap().paused = true; }
                        Cmd::Seek(s) => { let _ = soap(&d, "Seek", &format!("<Unit>REL_TIME</Unit><Target>{}</Target>", hms(s))).await; }
                        Cmd::Load(u, ct, at, meta) => {
                            let (t, img) = meta.unwrap_or((title_fallback(), None));
                            if load(&d, &u, &ct, &t, img.as_deref(), at).await.is_err() { st.lock().unwrap().failed = true; }
                        }
                        Cmd::Stop => { let _ = soap(&d, "Stop", "").await; st.lock().unwrap().ended = true; break; }
                    }
                }
                _ = tick.tick() => {
                    let Ok(info) = soap(&d, "GetTransportInfo", "").await else { continue };
                    let state = tag(&info, "CurrentTransportState").unwrap_or_default();
                    if let Ok(pos) = soap(&d, "GetPositionInfo", "").await {
                        if let Some(t) = tag(&pos, "RelTime").filter(|t| t.contains(':')) {
                            st.lock().unwrap().pos = parse_hms(&unesc(&t));
                        }
                    }
                    let mut s = st.lock().unwrap();
                    match state.as_str() {
                        "PLAYING" => { started = true; s.paused = false; }
                        "PAUSED_PLAYBACK" => { started = true; s.paused = true; }
                        "STOPPED" | "NO_MEDIA_PRESENT" if started => { s.ended = true; break; }
                        _ => {}
                    }
                }
            }
        }
    });
    Ok(Cast::from_parts(tx, status))
}

fn title_fallback() -> String {
    "Foyer".into()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_urls_and_times() {
        assert_eq!(split("http://192.168.1.5:49152/desc.xml"), Some(("192.168.1.5".into(), 49152, "/desc.xml".into())));
        assert_eq!(hms(3725.0), "1:02:05");
        assert_eq!(parse_hms("0:01:30"), 90.0);
        assert_eq!(tag("<a><b> x </b></a>", "b").as_deref(), Some("x"));
    }
}
