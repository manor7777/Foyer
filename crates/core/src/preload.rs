//! The start of the next episode, fetched into memory while the current one ends, so it opens without waiting for a
//! distant server.
//!
//! `Preload` downloads the first part of the file and its last bytes (where many files keep their seek index).
//! `Preload::serve` then puts a tiny web server on this device's loopback address in front of the real file: what is
//! in memory is answered at once and everything else is passed through from the media server, so the player sees one
//! ordinary file it can seek in.

use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, RANGE};
use reqwest::{Client, Response, StatusCode};
use std::io::{Error, ErrorKind, Result as IoResult};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::task::{JoinHandle, JoinSet};

/// Matroska and MP4 files often keep their index at the end, and a player reads it while opening.
const TAIL: u64 = 2 << 20;
/// Less than this is not worth serving from memory.
const USEFUL: usize = 256 << 10;

/// How much of a file to fetch: about 20 seconds of it, within limits.
pub fn head_bytes(bits_per_sec: Option<i64>, small_device: bool) -> u64 {
    let most = if small_device { 24 } else { 64 } << 20;
    match bits_per_sec.filter(|b| *b > 0) {
        Some(b) => (b as u64 / 8 * 20).clamp(8 << 20, most),
        None => 24 << 20,
    }
}

/// Starts at least this long before the credits, when the server has marked them.
const BEFORE_CREDITS: f64 = 45.0;

/// The position (seconds) at which to start fetching the next episode: `lead` before the end, or sooner when "Play
/// next" is offered earlier than that. A short video is at least half over first.
pub fn start_at(duration: f64, lead: f64, credits: Option<f64>, prompt: f64) -> f64 {
    let at = (duration - lead).max(duration / 2.0);
    at.min(prompt).min(credits.map_or(f64::MAX, |c| c - BEFORE_CREDITS))
}

#[derive(Default)]
struct Data {
    head: Vec<u8>,
    tail: Vec<u8>,
    total: u64,
    kind: String,
}

pub struct Preload {
    data: Arc<Mutex<Data>>,
    task: JoinHandle<()>,
}

impl Drop for Preload {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn client() -> Result<Client, String> {
    Client::builder().connect_timeout(Duration::from_secs(8)).read_timeout(Duration::from_secs(30)).build().map_err(|e| e.to_string())
}

/// Bytes `from..=to` of the file, or None if the server doesn't do ranges.
async fn range(http: &Client, url: &str, from: u64, to: u64) -> Option<Response> {
    let r = http.get(url).header(RANGE, format!("bytes={from}-{to}")).send().await.ok()?;
    (r.status() == StatusCode::PARTIAL_CONTENT).then_some(r)
}

fn total_of(r: &Response) -> Option<u64> {
    r.headers().get(CONTENT_RANGE)?.to_str().ok()?.rsplit_once('/')?.1.trim().parse().ok()
}

impl Preload {
    /// Starts fetching the first `head` bytes of `url` in the background.
    pub fn start(rt: &Handle, url: String, head: u64) -> Self {
        let data = Arc::new(Mutex::new(Data::default()));
        let out = data.clone();
        let task = rt.spawn(async move {
            let Ok(http) = client() else { return };
            let Some(mut r) = range(&http, &url, 0, head.max(1) - 1).await else { return };
            let Some(total) = total_of(&r) else { return };
            {
                let mut d = out.lock().unwrap();
                d.total = total;
                d.head.reserve_exact(head.min(total) as usize);
                d.kind = r.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream").to_string();
            }
            let tail = async {
                if total > head + TAIL {
                    if let Some(r) = range(&http, &url, total - TAIL, total - 1).await {
                        if let Ok(b) = r.bytes().await {
                            if b.len() as u64 == TAIL {
                                out.lock().unwrap().tail = b.to_vec();
                            }
                        }
                    }
                }
            };
            let first = async {
                while let Ok(Some(chunk)) = r.chunk().await {
                    out.lock().unwrap().head.extend_from_slice(&chunk);
                }
            };
            tokio::join!(first, tail);
        });
        Preload { data, task }
    }

    /// Bytes of the start fetched so far.
    pub fn loaded(&self) -> usize {
        self.data.lock().unwrap().head.len()
    }

    /// Stops fetching and serves the file at a local address, passing on what is not in memory from `url`.
    /// None when too little had arrived to help.
    pub async fn serve(self, url: String) -> Option<Served> {
        self.task.abort();
        let data = std::mem::take(&mut *self.data.lock().unwrap());
        if data.head.len() < USEFUL.min(data.total.max(1) as usize) {
            return None;
        }
        let http = client().ok()?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.ok()?;
        // Only the player is told this path, so other programs here can't read the file.
        let path = format!("/{}", uuid::Uuid::new_v4().simple());
        let local = format!("http://{}{path}", listener.local_addr().ok()?);
        let shared = Arc::new((data, http, url, path));
        let task = tokio::spawn(async move {
            // Dropped, and so ended, together with this task.
            let mut open = JoinSet::new();
            loop {
                tokio::select! {
                    conn = listener.accept() => match conn {
                        Ok((sock, _)) => {
                            let s = shared.clone();
                            open.spawn(async move {
                                let _ = answer(sock, &s.0, &s.1, &s.2, &s.3).await;
                            });
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                    },
                    Some(_) = open.join_next() => {}
                }
            }
        });
        Some(Served { url: local, task })
    }
}

/// A file being served on this device; it stops when dropped.
pub struct Served {
    pub url: String,
    task: JoinHandle<()>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// `bytes=a-b` or `bytes=a-` as an inclusive range within `total`. None: not satisfiable.
fn parse_range(value: &str, total: u64) -> Option<(u64, u64)> {
    let (a, b) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
    let from: u64 = a.trim().parse().ok()?;
    let to = if b.trim().is_empty() { total.checked_sub(1)? } else { b.trim().parse::<u64>().ok()?.min(total.checked_sub(1)?) };
    (from <= to).then_some((from, to))
}

async fn answer(mut sock: TcpStream, data: &Data, http: &Client, url: &str, path: &str) -> IoResult<()> {
    let _ = sock.set_nodelay(true);
    let mut req = Vec::new();
    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
        let mut buf = [0u8; 2048];
        let n = sock.read(&mut buf).await?;
        if n == 0 || req.len() > 32 << 10 {
            return Ok(());
        }
        req.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8_lossy(&req);
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (method, asked) = (first.next().unwrap_or_default(), first.next().unwrap_or_default());
    if asked != path || !matches!(method, "GET" | "HEAD") {
        return sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
    }
    let wanted = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("range")).map(|(_, v)| v.to_string());
    let (from, to) = match &wanted {
        None => (0, data.total - 1),
        Some(v) => match parse_range(v, data.total) {
            Some(r) => r,
            None => {
                let head = format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", data.total);
                return sock.write_all(head.as_bytes()).await;
            }
        },
    };
    let status = if wanted.is_some() { format!("206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}", data.total) } else { "200 OK".into() };
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", data.kind, to - from + 1);
    sock.write_all(head.as_bytes()).await?;
    if method == "HEAD" {
        return Ok(());
    }
    body(&mut sock, data, http, url, from, to).await?;
    sock.shutdown().await
}

async fn body(sock: &mut TcpStream, data: &Data, http: &Client, url: &str, from: u64, to: u64) -> IoResult<()> {
    let head_end = data.head.len() as u64;
    let tail_start = data.total - data.tail.len() as u64;
    let mut pos = from;
    let mut failures = 0;
    while pos <= to {
        if pos < head_end {
            let end = head_end.min(to + 1);
            sock.write_all(&data.head[pos as usize..end as usize]).await?;
            pos = end;
        } else if pos >= tail_start {
            sock.write_all(&data.tail[(pos - tail_start) as usize..(to + 1 - tail_start) as usize]).await?;
            pos = to + 1;
        } else {
            let last = to.min(tail_start - 1);
            let before = pos;
            if let Some(mut r) = range(http, url, pos, last).await {
                while let Ok(Some(chunk)) = r.chunk().await {
                    // Never more than was asked for, whatever the server sends.
                    let n = (chunk.len() as u64).min(last + 1 - pos) as usize;
                    sock.write_all(&chunk[..n]).await?;
                    pos += n as u64;
                    if pos > last {
                        break;
                    }
                }
            }
            // The connection dropped (a long pause does that): pick up where it stopped.
            if pos <= last {
                failures = if pos > before { 0 } else { failures + 1 };
                if failures > 4 {
                    return Err(Error::new(ErrorKind::BrokenPipe, "the media server stopped answering"));
                }
                tokio::time::sleep(Duration::from_millis(300 * (failures + 1))).await;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A media server with byte ranges that hangs up after `cut` bytes of any answer.
    async fn origin(file: Arc<Vec<u8>>, cut: usize, hits: Arc<AtomicUsize>, ranges: bool) -> String {
        let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("http://{}/file", l.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let (file, hits) = (file.clone(), hits.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                    let v = req.lines().find_map(|l| l.strip_prefix("range:")).unwrap_or("bytes=0-").to_string();
                    let (a, b) = parse_range(&v, file.len() as u64).unwrap();
                    hits.fetch_add(1, Ordering::SeqCst);
                    let part = &file[a as usize..=b as usize];
                    let status = if ranges { format!("206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}", file.len()) } else { "200 OK".into() };
                    let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", part.len()).as_bytes()).await;
                    let _ = s.write_all(&part[..part.len().min(cut)]).await;
                });
            }
        });
        url
    }

    async fn ready(p: &Preload, bytes: usize) {
        for _ in 0..200 {
            if p.loaded() >= bytes && p.data.lock().unwrap().tail.len() as u64 == TAIL {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the preload never finished");
    }

    fn sample(n: usize) -> Arc<Vec<u8>> {
        Arc::new((0..n).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_seamless_file_from_memory_and_server() {
        const MB: usize = 1 << 20;
        let file = sample(12 * MB);
        let hits = Arc::new(AtomicUsize::new(0));
        // Hanging up after 3 MB also proves that a dropped connection is picked up again.
        let url = origin(file.clone(), 3 * MB, hits.clone(), true).await;
        let p = Preload::start(&Handle::current(), url.clone(), 3 * MB as u64);
        ready(&p, 3 * MB).await;
        let fetched = hits.load(Ordering::SeqCst);
        let s = p.serve(url).await.expect("serves");
        let http = client().unwrap();
        // The start and the end come from memory alone.
        for (a, b) in [(0, 3 * MB - 1), (100, 2000), (11 * MB, 12 * MB - 1)] {
            let r = range(&http, &s.url, a as u64, b as u64).await.unwrap();
            assert_eq!(total_of(&r), Some(file.len() as u64));
            assert!(r.bytes().await.unwrap()[..] == file[a..=b]);
        }
        assert_eq!(hits.load(Ordering::SeqCst), fetched, "nothing was asked of the server");
        // Across both edges, from the middle, and the whole file without a range.
        for (a, b) in [(2 * MB, 11 * MB), (5 * MB + 7, 12 * MB - 1)] {
            assert!(range(&http, &s.url, a as u64, b as u64).await.unwrap().bytes().await.unwrap()[..] == file[a..=b]);
        }
        assert!(http.get(&s.url).send().await.unwrap().bytes().await.unwrap()[..] == file[..]);
        // Past the end, and any other path.
        assert_eq!(http.get(&s.url).header(RANGE, "bytes=99999999-").send().await.unwrap().status(), 416);
        assert_eq!(http.get(format!("{}x", s.url)).send().await.unwrap().status(), 404);
        // Gone once dropped.
        let local = s.url.clone();
        drop(s);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(http.get(local).send().await.is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_without_ranges_is_left_alone() {
        let url = origin(sample(1 << 20), usize::MAX, Default::default(), false).await;
        let p = Preload::start(&Handle::current(), url.clone(), 1 << 19);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(p.serve(url).await.is_none());
    }

    #[test]
    fn starts_the_chosen_time_before_the_end_and_never_after_the_prompt() {
        let end = 2400.0;
        assert_eq!(start_at(end, 180.0, None, end - 40.0), end - 180.0);
        assert_eq!(start_at(end, 30.0, None, end - 40.0), end - 40.0);
        assert_eq!(start_at(end, 30.0, None, f64::MAX), end - 30.0);
        // long credits: ready before the prompt that comes with them
        assert_eq!(start_at(end, 60.0, Some(end - 200.0), end - 200.0), end - 245.0);
        // a three-minute short doesn't fetch two files from the first second
        assert_eq!(start_at(180.0, 240.0, None, f64::MAX), 90.0);
    }

    #[test]
    fn sizes() {
        assert_eq!(head_bytes(Some(8_000_000), false), 20_000_000);
        assert_eq!(head_bytes(Some(1_000_000), false), 8 << 20);
        assert_eq!(head_bytes(Some(90_000_000), false), 64 << 20);
        assert_eq!(head_bytes(Some(90_000_000), true), 24 << 20);
    }
}
