//! Plays a plain green clip into a real window through the same libmpv render path the app uses, and reads the
//! window's pixels back: the video must show, the interface must still draw correctly on top of it, the video must come
//! back after the graphics surface is lost and made again (Android does that whenever the app is left), and the end of
//! the file must be reported as finished (auto-play next depends on that). The Linux workflow runs this on a virtual
//! screen against each distribution's own libmpv.
//!
//! `cargo run -p foyer --example videotest`
use std::cell::Cell;
use std::ffi::{c_void, CStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

slint::slint! {
    export component TestWindow inherits Window {
        in property <string> label: "";
        width: 320px;
        height: 240px;
        background: black;
        Rectangle {
            x: 0; y: 0; width: 160px; height: 60px;
            background: #ff0000;
            Text { text: root.label; color: white; font-size: 24px; }
        }
    }
}

type ClearColor = unsafe extern "system" fn(f32, f32, f32, f32);
type GetFloat = unsafe extern "system" fn(u32, *mut f32);
type ReadPixels = unsafe extern "system" fn(i32, i32, i32, i32, u32, u32, *mut c_void);

fn main() {
    // A five second 64x48 clip in plain green, written as raw video so no encoder is needed.
    let clip = std::env::temp_dir().join(format!("foyer-videotest-{}.y4m", std::process::id()));
    let mut data = b"YUV4MPEG2 W64 H48 F5:1 Ip A1:1 C420jpeg\n".to_vec();
    for _ in 0..25 {
        data.extend_from_slice(b"FRAME\n");
        data.extend(std::iter::repeat_n(145u8, 64 * 48));
        data.extend(std::iter::repeat_n(54u8, 32 * 24));
        data.extend(std::iter::repeat_n(34u8, 32 * 24));
    }
    std::fs::write(&clip, data).expect("write the test clip");
    // Silence beside it: a file with sound carries on without its picture, which is how the surface loss showed.
    let sound = clip.with_extension("wav");
    let (rate, bytes) = (8000u32, 5 * 8000u32);
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&(36 + bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(b"\x01\0\x08\0data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    wav.extend(std::iter::repeat_n(128u8, bytes as usize));
    std::fs::write(&sound, wav).expect("write the test sound");

    let ui = TestWindow::new().expect("create the window");
    let weak = ui.as_weak();
    let surface = {
        let weak = weak.clone();
        player::Surface::new(move || {
            let _ = weak.upgrade_in_event_loop(|ui| ui.window().request_redraw());
        })
    };
    let s = surface.clone();
    let (keep, controls) = std::sync::mpsc::channel();
    // Frames counted since new text was put on screen over the playing video.
    let since_label = Cell::new(None::<u32>);
    let mini_frames = Cell::new(0);
    player::set_keep_gl_state(true);
    // Once the picture is right, the surface is "lost" a single time and the picture has to return.
    let lost = Cell::new(false);
    let seen = Arc::new(AtomicBool::new(false));
    let seen_by_player = seen.clone();
    let log = std::env::temp_dir().join(format!("foyer-videotest-{}.log", std::process::id()));
    ui.window()
        .set_rendering_notifier(move |state, api| {
            let slint::GraphicsAPI::NativeOpenGL { get_proc_address } = api else { return };
            let Some(ui) = weak.upgrade() else { return };
            let size = ui.window().size();
            let (w, h) = (size.width as i32, size.height as i32);
            match state {
                slint::RenderingState::BeforeRendering => {
                    let gl = |name: &[u8]| get_proc_address(CStr::from_bytes_with_nul(name).unwrap());
                    // SAFETY: these are the signatures of the two functions named.
                    let (set, get): (ClearColor, GetFloat) = unsafe { (std::mem::transmute(gl(b"glClearColor\0")), std::mem::transmute(gl(b"glGetFloatv\0"))) };
                    // Android's renderer relies on the clear colour staying as it left it: if mpv's own stays behind,
                    // icons and shadows get black boxes. The first pictures go to the mini player's texture, whose
                    // shape differs from the clip's, so mpv has bars to clear.
                    let mine = [0.25f32, 0.5, 0.75, 0.0];
                    let mut after = [0f32; 4];
                    let small = mini_frames.get() < 5;
                    unsafe { set(mine[0], mine[1], mine[2], mine[3]) };
                    if s.render(*get_proc_address, w, h, small.then_some((200, 40))).is_some() {
                        mini_frames.set(mini_frames.get() + 1);
                    }
                    unsafe { get(0x0C22, after.as_mut_ptr()) };
                    if after != mine {
                        println!("FAIL: drawing the video changed the clear colour to {after:?}");
                        std::process::exit(1);
                    }
                }
                slint::RenderingState::AfterRendering => {
                    s.report_swap();
                    if seen.load(Ordering::SeqCst) {
                        return;
                    }
                    let p = get_proc_address(CStr::from_bytes_with_nul(b"glReadPixels\0").unwrap());
                    // SAFETY: glReadPixels has this signature, and the buffers match the requested sizes.
                    let read: ReadPixels = unsafe { std::mem::transmute(p) };
                    let mut centre = [0u8; 4];
                    // The red box is at the top left; OpenGL counts rows from the bottom.
                    let (bw, bh) = (w / 2, h / 4);
                    let mut boxed = vec![0u8; (bw * bh * 4) as usize];
                    unsafe {
                        read(w / 2, h / 2, 1, 1, 0x1908, 0x1401, centre.as_mut_ptr().cast());
                        read(0, h - bh, bw, bh, 0x1908, 0x1401, boxed.as_mut_ptr().cast());
                    }
                    let green = centre[1] > 150 && centre[0] < 100 && centre[2] < 100;
                    match since_label.get() {
                        None if green => {
                            since_label.set(Some(0));
                            ui.set_label("Foyer 0123".into());
                        }
                        Some(n) if n >= 5 => {
                            let total = (bw * bh) as usize;
                            let red = boxed.chunks(4).filter(|c| c[0] > 200 && c[1] < 60 && c[2] < 60).count();
                            let white = boxed.chunks(4).filter(|c| c[0] > 200 && c[1] > 200 && c[2] > 200).count();
                            println!("video pixel {centre:?}; text box: {red} red and {white} white of {total}");
                            // Mostly the box's red with some white letters: not blank, and not solid blocks.
                            let ok = green && red > total / 2 && white > total / 200 && white < total / 4;
                            if !ok {
                                println!("FAIL: the picture is wrong");
                                std::process::exit(1);
                            }
                            if lost.replace(true) {
                                println!("the video came back after the surface was lost");
                                seen.store(true, Ordering::SeqCst);
                                let _ = keep.send(player::Control::SetPause(false));
                            } else {
                                // Paused, so the still picture has to come back and not only the frames after it.
                                let _ = keep.send(player::Control::SetPause(true));
                                std::thread::sleep(std::time::Duration::from_millis(300));
                                s.teardown();
                                since_label.set(None);
                            }
                        }
                        Some(n) => since_label.set(Some(n + 1)),
                        None => {}
                    }
                    ui.window().request_redraw();
                }
                slint::RenderingState::RenderingTeardown => s.teardown(),
                _ => {}
            }
        })
        .expect("this renderer cannot draw video (OpenGL is required)");

    let url = clip.to_string_lossy().into_owned();
    std::thread::spawn(move || {
        let opts = player::Options {
            title: "test".into(),
            start_secs: 0.0,
            external_subs: Vec::new(),
            decoupled: false,
            audio_pos: None,
            hw_decode: true,
            hw_mode: 0,
            audio_level: 0,
            debug_log: Some(log.to_string_lossy().into_owned()),
            keep_open: false,
            // Exercises the picture-fit options (fill + 110% zoom) on the oldest libmpv the packages accept.
            picture: (1, 110),
            extra: vec![("audio-files".into(), sound.to_string_lossy().into_owned()), ("ao".into(), "null".into())],
        };
        let outcome = player::play(&url, &opts, &controls, &surface, &mut |_| {});
        let ok = outcome == player::Outcome::Finished && seen_by_player.load(Ordering::SeqCst);
        println!("{}: playback ended: {outcome:?}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            // mpv's own account, without the very detailed lines.
            for line in std::fs::read_to_string(&log).unwrap_or_default().lines() {
                if !line.contains("[d]") && !line.contains("Setting option") && line.len() < 250 {
                    println!("  {line}");
                }
            }
        }
        let _ = std::fs::remove_file(&log);
        // Ended on the window's own thread: from here, the graphics libraries were now and then unloaded while that
        // thread was still drawing, and a passed test crashed on its way out.
        let _ = slint::invoke_from_event_loop(move || std::process::exit(if ok { 0 } else { 1 }));
    });

    slint::Timer::single_shot(std::time::Duration::from_secs(30), || {
        println!("FAIL: no video, or no end of file, after 30 seconds");
        std::process::exit(1);
    });
    ui.run().expect("run the window");
}
