//! Small stills for the seek bar, made on this device when the server has none: a second, silent mpv
//! on the same file, rendered by the processor into memory. Nothing is written to disk, here or on the server.

use super::*;

const WIDTH: usize = 320;
const HEIGHT: usize = 180;
const STRIDE: usize = WIDTH * 4;

const PARAM_SW_SIZE: c_int = 17;
const PARAM_SW_FORMAT: c_int = 18;
const PARAM_SW_STRIDE: c_int = 19;
const PARAM_SW_POINTER: c_int = 20;
const EV_PLAYBACK_RESTART: c_int = 21;

pub struct Thumbnailer {
    api: Api,
    mpv: *mut c_void,
    render: *mut c_void,
}

impl Thumbnailer {
    /// Opens `url` paused. Blocks until the first frame is ready, so call it off the UI thread.
    pub fn open(url: &str) -> Result<Self, String> {
        let api = api()?;
        // SAFETY: libmpv's documented C API; the handles stay on the thread that owns this value.
        unsafe {
            let mpv = (api.create)();
            if mpv.is_null() {
                return Err("mpv_create failed".into());
            }
            let mut me = Thumbnailer { api, mpv, render: std::ptr::null_mut() };
            // Cheapest possible decoding: key frames, no sound, no subtitles, hardly any read-ahead.
            for (k, v) in [
                ("vo", "libmpv"),
                ("ao", "null"),
                ("aid", "no"),
                ("sid", "no"),
                ("pause", "yes"),
                ("keep-open", "yes"),
                ("hr-seek", "no"),
                ("hwdec", "no"),
                ("load-scripts", "no"),
                ("ytdl", "no"),
                ("audio-display", "no"),
                ("demuxer-readahead-secs", "0"),
                ("demuxer-max-bytes", "16MiB"),
                ("demuxer-max-back-bytes", "1MiB"),
                ("vd-lavc-fast", "yes"),
                ("vd-lavc-skiploopfilter", "all"),
                ("vd-lavc-threads", "2"),
                ("sws-fast", "yes"),
                ("network-timeout", "15"),
            ] {
                let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default());
                (api.set_opt)(mpv, k.as_ptr(), v.as_ptr());
            }
            if (api.init)(mpv) < 0 {
                return Err("mpv_initialize failed".into());
            }
            let kind = CString::new("sw").unwrap_or_default();
            let mut params = [RenderParam { kind: PARAM_API_TYPE, data: kind.as_ptr() as *mut c_void }, RenderParam { kind: 0, data: std::ptr::null_mut() }];
            if (api.render_create)(&mut me.render, mpv, params.as_mut_ptr()) < 0 {
                me.render = std::ptr::null_mut();
                return Err("this libmpv can't render in software".into());
            }
            if !me.command(&["loadfile", url]) || !me.wait_for_frame() {
                return Err("couldn't open the video for thumbnails".into());
            }
            Ok(me)
        }
    }

    /// The picture near `secs` (the key frame at or before it) as width, height and RGBA bytes.
    pub fn frame(&mut self, secs: f64) -> Option<(u32, u32, Vec<u8>)> {
        // SAFETY: as in `open`; the buffer outlives the render call and has the size it is told.
        unsafe {
            // Anything left over from the last seek must not be taken for this one's.
            while (*(self.api.wait)(self.mpv, 0.0)).event_id != 0 {}
            if !self.command(&["seek", &format!("{:.3}", secs.max(0.0)), "absolute+keyframes"]) || !self.wait_for_frame() {
                return None;
            }
            let mut pixels = vec![0u8; STRIDE * HEIGHT];
            let mut size: [c_int; 2] = [WIDTH as c_int, HEIGHT as c_int];
            let mut stride: usize = STRIDE;
            let format = CString::new("rgb0").unwrap_or_default();
            let mut wait: c_int = 0;
            let mut params = [
                RenderParam { kind: PARAM_SW_SIZE, data: size.as_mut_ptr() as *mut c_void },
                RenderParam { kind: PARAM_SW_FORMAT, data: format.as_ptr() as *mut c_void },
                RenderParam { kind: PARAM_SW_STRIDE, data: &mut stride as *mut usize as *mut c_void },
                RenderParam { kind: PARAM_SW_POINTER, data: pixels.as_mut_ptr() as *mut c_void },
                RenderParam { kind: PARAM_BLOCK_FOR_TARGET_TIME, data: &mut wait as *mut c_int as *mut c_void },
                RenderParam { kind: 0, data: std::ptr::null_mut() },
            ];
            (self.api.render_update)(self.render);
            if (self.api.render_render)(self.render, params.as_mut_ptr()) < 0 {
                return None;
            }
            // The fourth byte is padding, not opacity.
            pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            Some((WIDTH as u32, HEIGHT as u32, pixels))
        }
    }

    fn command(&self, args: &[&str]) -> bool {
        let owned: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap_or_default()).collect();
        let mut argv: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        argv.push(std::ptr::null());
        // SAFETY: a null-terminated array of live C strings.
        unsafe { (self.api.command)(self.mpv, argv.as_ptr()) >= 0 }
    }

    fn wait_for_frame(&self) -> bool {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            // SAFETY: the returned event is valid until the next wait on this handle.
            match unsafe { (*(self.api.wait)(self.mpv, 0.1)).event_id } {
                EV_PLAYBACK_RESTART => return true,
                EV_END_FILE | EV_SHUTDOWN => return false,
                _ => {}
            }
        }
        false
    }
}

impl Drop for Thumbnailer {
    fn drop(&mut self) {
        if !self.render.is_null() {
            // SAFETY: created by this value and freed once, before its core.
            unsafe { (self.api.render_free)(self.render) };
        }
        destroy_core(self.api, self.mpv);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a libmpv on the machine, as `system_libmpv_starts` does.
    #[test]
    fn stills_differ_along_a_video() {
        if !cfg!(target_os = "linux") || api().is_err() {
            return;
        }
        let mut t = Thumbnailer::open("av://lavfi:testsrc=duration=60:size=640x360:rate=25").expect("opens");
        let a = t.frame(5.0).expect("a frame");
        let b = t.frame(40.0).expect("a later frame");
        assert_eq!((a.0, a.1, a.2.len()), (320, 180, 320 * 180 * 4));
        assert!(a.2.iter().step_by(4).any(|&v| v > 0), "not black");
        assert!(a.2 != b.2, "the picture follows the position");
    }
}
