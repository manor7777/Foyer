//! The picture shown above the seek bar while scrubbing. The server's own thumbnails are used when it has
//! already made them; otherwise this device takes stills from the video, in memory only.

use super::*;
use std::sync::mpsc;

/// One playback's worker. Dropping the sender ends it.
static WORKER: Mutex<Option<mpsc::Sender<f64>>> = Mutex::new(None);

pub struct Source {
    pub client: Client,
    pub uid: String,
    pub item: Item,
    pub source_id: String,
    /// The original file (a server stream or a download), never a transcode: seeking one restarts it.
    pub url: String,
    pub downloaded: bool,
}

/// How many stills one video is divided into (about 23 MB at most).
const STEPS: f64 = 100.0;

enum Maker {
    Bif(Vec<u8>),
    Sheets(emby_api::Trickplay, Option<(u32, image::RgbaImage)>),
    Local(Option<player::Thumbnailer>),
}

fn buffer(w: u32, h: u32, rgba: &[u8]) -> SharedPixelBuffer<Rgba8Pixel> {
    SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba, w, h)
}

/// Gets ready for a new video. Nothing is opened or fetched until the first `request`.
pub fn start(rt: tokio::runtime::Handle, ui: slint::Weak<AppWindow>, src: Source) {
    let (tx, rx) = mpsc::channel::<f64>();
    *WORKER.lock().unwrap() = Some(tx);
    let _ = slint::invoke_from_event_loop({
        let ui = ui.clone();
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_preview_image(Image::default());
            }
        }
    });
    let spawned = std::thread::Builder::new().name("thumbnails".into()).spawn(move || {
        let Ok(mut wanted) = rx.recv() else { return };
        let mut maker = if src.downloaded {
            Maker::Local(None)
        } else if let Some(t) = rt.block_on(src.client.trickplay(&src.uid, &src.item.id, &src.source_id)) {
            Maker::Sheets(t, None)
        } else {
            match rt.block_on(src.client.bif(&src.item)).filter(|b| foyer_core::bif::picture(b, 0.0).is_some()) {
                Some(b) => Maker::Bif(b),
                None => Maker::Local(None),
            }
        };
        let duration = src.item.run_time_ticks.unwrap_or(0) as f64 / TICKS_PER_SEC as f64;
        let step = (duration / STEPS).max(5.0);
        let mut cache: std::collections::HashMap<u64, SharedPixelBuffer<Rgba8Pixel>> = Default::default();
        loop {
            // Only where the pointer is now matters.
            while let Ok(newer) = rx.try_recv() {
                wanted = newer;
            }
            let slot = (wanted.max(0.0) / step) as u64;
            if !cache.contains_key(&slot) {
                match make(&mut maker, &rt, &src, slot as f64 * step) {
                    Ok(Some(b)) => {
                        cache.insert(slot, b);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        applog(&format!("thumbnails: {e}"));
                        return;
                    }
                }
            }
            if let Some(b) = cache.get(&slot).cloned() {
                let ui = ui.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui.upgrade() {
                        ui.set_preview_image(Image::from_rgba8(b));
                    }
                });
            }
            match rx.recv() {
                Ok(next) => wanted = next,
                Err(_) => return,
            }
        }
    });
    if let Err(e) = spawned {
        applog(&format!("thumbnails: {e}"));
    }
}

fn make(maker: &mut Maker, rt: &tokio::runtime::Handle, src: &Source, secs: f64) -> Result<Option<SharedPixelBuffer<Rgba8Pixel>>, String> {
    let decode = |bytes: &[u8]| image::load_from_memory(bytes).ok().map(|i| i.to_rgba8());
    Ok(match maker {
        Maker::Bif(data) => foyer_core::bif::picture(data, secs).and_then(decode).map(|i| buffer(i.width(), i.height(), i.as_raw())),
        Maker::Sheets(t, sheet) => {
            let Some((n, x, y)) = t.place(secs) else { return Ok(None) };
            if sheet.as_ref().is_none_or(|s| s.0 != n) {
                let url = src.client.trickplay_url(&src.item.id, &src.source_id, t.width, n).ok_or("not signed in")?;
                let bytes = rt.block_on(src.client.fetch_bytes(&url)).map_err(|e| e.to_string());
                *sheet = bytes.ok().and_then(|b| decode(&b)).map(|i| (n, i));
            }
            sheet.as_ref().filter(|(_, i)| x + t.width <= i.width() && y + t.height <= i.height()).map(|(_, i)| {
                let tile = image::imageops::crop_imm(i, x, y, t.width, t.height).to_image();
                buffer(t.width, t.height, tile.as_raw())
            })
        }
        Maker::Local(player) => {
            if player.is_none() {
                *player = Some(player::Thumbnailer::open(&src.url)?);
            }
            player.as_mut().and_then(|p| p.frame(secs)).map(|(w, h, rgba)| buffer(w, h, &rgba))
        }
    })
}

pub fn request(secs: f64) {
    if let Some(tx) = &*WORKER.lock().unwrap() {
        let _ = tx.send(secs);
    }
}

pub fn stop() {
    *WORKER.lock().unwrap() = None;
}
