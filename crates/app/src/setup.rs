//! Signing in from a phone: the code on the sign-in screen, and what happens with the details typed on the phone.
//! The sealing and the messages are in `foyer_core::pair`, the web page in `setup-page/`.

use super::*;
use foyer_core::pair::{self, Answer, Pair, Setup};
use seerr_api::Seerr;

#[derive(Default)]
pub struct SetupState {
    pair: Option<Arc<tokio::sync::Mutex<Pair>>>,
    shown: Option<Instant>,
    /// The phone sent details and is waiting to hear how it went.
    waiting: bool,
    /// Seerr to sign in to once the media server has let us in.
    seerr: Option<SeerrLogin>,
}

struct SeerrLogin {
    url: String,
    user: String,
    pass: String,
    /// Not the media server's login, but one typed for requests alone.
    own: bool,
}

impl SeerrLogin {
    fn from(m: &Setup) -> Option<SeerrLogin> {
        let url = m.seerr.trim().to_string();
        let own = !m.seerr_user.trim().is_empty();
        let (user, pass) = if own { (&m.seerr_user, &m.seerr_pass) } else { (&m.user, &m.pass) };
        (!url.is_empty()).then(|| SeerrLogin { url, user: user.trim().to_string(), pass: pass.clone(), own })
    }

    /// Whether to try Seerr's own accounts (they go by email address) before the media server's.
    fn local_first(&self) -> bool {
        self.own && self.user.contains('@')
    }
}

/// SetupUi.state
const SHOWING: i32 = 0;
const SIGNING_IN: i32 = 1;
const EXPIRED: i32 = 2;
const OFFLINE: i32 = 3;

/// The QR code for an address, dark on white with its margin.
pub fn code_image(text: &str) -> Option<Image> {
    let (w, dark) = pair::qr(text)?;
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, w as u32);
    for (px, d) in buf.make_mut_slice().iter_mut().zip(dark) {
        let v = if d { 0 } else { 255 };
        *px = Rgba8Pixel { r: v, g: v, b: v, a: 255 };
    }
    Some(Image::from_rgba8(buf))
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<SetupUi>();
    g.set_on(pair::setup_url().is_some());
    let c = ctx.clone();
    g.on_start(move |fresh| c.setup_start(fresh));
    let c = ctx.clone();
    g.on_poll(move || c.setup_poll());
}

impl Ctx {
    /// Shows a code. One that still works is kept unless a `fresh` one is asked for.
    fn setup_start(&self, fresh: bool) {
        let (Some(ui), Some(url)) = (self.ui.upgrade(), pair::setup_url()) else { return };
        let live = {
            let s = self.st.lock().unwrap();
            s.setup.pair.is_some() && s.setup.shown.is_some_and(|t| t.elapsed() < pair::LIFE)
        };
        if live && !fresh {
            return;
        }
        let Some(p) = Pair::new(url) else { return };
        let g = ui.global::<SetupUi>();
        g.set_code(code_image(&p.link()).unwrap_or_default());
        g.set_state(SHOWING);
        self.st.lock().unwrap().setup = SetupState { pair: Some(Arc::new(tokio::sync::Mutex::new(p))), shown: Some(Instant::now()), ..Default::default() };
    }

    /// Asks whether the phone has sent something; called every few seconds while the code is on screen.
    fn setup_poll(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let pair = {
            let mut s = self.st.lock().unwrap();
            if s.setup.waiting {
                return;
            }
            if s.setup.shown.is_some_and(|t| t.elapsed() >= pair::LIFE) {
                s.setup = Default::default();
                ui.global::<SetupUi>().set_state(EXPIRED);
                return;
            }
            s.setup.pair.clone()
        };
        let Some(pair) = pair else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            // Still busy with the last question.
            let Ok(mut p) = pair.try_lock() else { return };
            let got = p.collect().await;
            drop(p);
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                {
                    // Another code since, or no longer signing in.
                    let mut s = ctx.st.lock().unwrap();
                    if !s.setup.pair.as_ref().is_some_and(|x| Arc::ptr_eq(x, &pair)) || ui.get_page() != "login" {
                        return;
                    }
                    s.setup.waiting = matches!(got, Ok(Some(_)));
                }
                let g = ui.global::<SetupUi>();
                match got {
                    Ok(Some(setup)) => {
                        g.set_state(SIGNING_IN);
                        ctx.setup_sign_in(setup);
                    }
                    Ok(None) => g.set_state(SHOWING),
                    Err(e) => {
                        applog(&format!("phone set-up: {e}"));
                        g.set_state(OFFLINE);
                    }
                }
            });
        });
    }

    fn setup_sign_in(&self, m: Setup) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.cancel_plex_pick();
        self.st.lock().unwrap().setup.seerr = SeerrLogin::from(&m);
        let kinds = emby_api::Kind::ALL.len() as i32;
        let plex = emby_api::Kind::ALL.iter().position(|k| *k == emby_api::Kind::Plex).unwrap_or(0) as i32;
        match m.how.as_str() {
            "plex" | "connect" => {
                let kind = if m.how == "plex" { plex } else { kinds };
                ui.set_login_kind(kind);
                ui.set_server_text("".into());
                self.login(String::new(), m.user, m.pass, kind);
            }
            _ => {
                ui.set_busy(true);
                ui.set_login_error("".into());
                ui.set_server_text(m.server.as_str().into());
                let ctx = self.clone();
                self.rt.spawn(async move {
                    let found = emby_api::find(&m.server).await;
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = ctx.ui.upgrade() else { return };
                        ui.set_busy(false);
                        let Some((base, kind)) = found else {
                            return ctx.login_failed(&ui, &format!("No Emby or Jellyfin server answered at {}. Check the address.", m.server));
                        };
                        let kind = emby_api::Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0) as i32;
                        ui.set_login_kind(kind);
                        ui.set_server_text(base.as_str().into());
                        ctx.login(base, m.user, m.pass, kind);
                    });
                });
            }
        }
    }

    /// A sign-in that didn't work: says so on the sign-in screen, and on the phone if that is where it came from.
    pub(crate) fn login_failed(&self, ui: &AppWindow, text: &str) {
        ui.set_login_error(text.into());
        self.st.lock().unwrap().setup.seerr = None;
        self.setup_answer("error", text.to_string());
        ui.global::<SetupUi>().set_state(SHOWING);
    }

    /// The account has several servers: the choice is made here, not on the phone.
    pub(crate) fn setup_choose(&self, ui: &AppWindow) {
        self.setup_answer("choose", "Now choose your server in Foyer, on your other screen.".into());
        ui.global::<SetupUi>().set_state(SHOWING);
    }

    fn setup_answer(&self, state: &'static str, text: String) {
        let pair = {
            let mut s = self.st.lock().unwrap();
            if !std::mem::take(&mut s.setup.waiting) {
                return;
            }
            s.setup.pair.clone()
        };
        if let Some(pair) = pair {
            self.rt.spawn(async move { pair.lock().await.answer(&Answer { state, text }).await });
        }
    }

    /// Signed in, from the phone or not: the code is finished with. Signs in to Seerr too if the phone gave its address.
    pub(crate) fn setup_done(&self, user: &str) {
        let done = std::mem::take(&mut self.st.lock().unwrap().setup);
        let pair = done.pair.filter(|_| done.waiting);
        let hello = format!("Foyer is signed in as {user}. You can close this page.");
        let seerr = done.seerr;
        if pair.is_none() && seerr.is_none() {
            return;
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let text = match seerr {
                Some(login) => match ctx.setup_seerr(&login).await {
                    Ok(()) => format!("{hello} Requests are set up too."),
                    Err(e) => format!("{hello} Requests couldn't sign in ({}): open Requests in Foyer to finish that.", e.trim_end_matches('.')),
                },
                None => hello,
            };
            if let Some(pair) = pair {
                pair.lock().await.answer(&Answer { state: "ok", text }).await;
            }
        });
    }

    async fn setup_seerr(&self, login: &SeerrLogin) -> Result<(), String> {
        let plex = {
            let s = self.st.lock().unwrap();
            (s.cfg.kind == emby_api::Kind::Plex && !login.own).then(|| s.cfg.token.clone())
        };
        let mut client = Seerr::new(&login.url);
        let (user, pass) = (login.user.as_str(), login.pass.as_str());
        let mut res = match &plex {
            Some(t) => client.login_plex(t).await,
            None if login.local_first() => client.login_local(user, pass).await,
            None => client.login_media_server(user, pass).await,
        };
        // An email address can also be the media server's user name.
        if login.local_first() && matches!(res, Err(seerr_api::Error::BadLogin)) {
            res = client.login_media_server(user, pass).await;
        }
        let base = client.base().to_string();
        let (user, err) = match res {
            Ok(u) => (Some(u), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let ctx = self.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ctx.ui.upgrade() else { return };
            {
                let mut s = ctx.st.lock().unwrap();
                s.cfg.seerr_enabled = true;
                s.cfg.seerr_url = base.clone();
                s.cfg.seerr_cookie = if user.is_some() { client.cookie().unwrap_or_default().to_string() } else { String::new() };
                save_config(&s.cfg);
                s.sr.client = user.is_some().then_some(client);
                s.sr.user = user;
            }
            ui.set_seerr_on(true);
            ui.set_sr_url(base.into());
            ctx.sr_apply_user(&ui);
        });
        err.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_use_the_same_login_unless_another_is_given() {
        let m = Setup { user: "sam".into(), pass: "one".into(), ..Default::default() };
        assert!(SeerrLogin::from(&m).is_none(), "no address, no requests");
        let same = SeerrLogin::from(&Setup { seerr: " r.example ".into(), ..m.clone() }).unwrap();
        assert_eq!((same.url.as_str(), same.user.as_str(), same.pass.as_str(), same.local_first()), ("r.example", "sam", "one", false));
        // The media server's login can be an email address too, and is still the media server's.
        let mail = SeerrLogin::from(&Setup { seerr: "r.example".into(), user: "a@b.c".into(), ..m.clone() }).unwrap();
        assert!(!mail.own && !mail.local_first());
        let own = SeerrLogin::from(&Setup { seerr: "r.example".into(), seerr_user: "s@b.c".into(), seerr_pass: "two".into(), ..m }).unwrap();
        assert_eq!((own.user.as_str(), own.pass.as_str(), own.own, own.local_first()), ("s@b.c", "two", true, true));
    }
}
