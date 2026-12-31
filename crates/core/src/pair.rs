//! Setting Foyer up from a phone. Foyer shows a QR code with the address of a web page (`setup-page/`, a Cloudflare
//! Worker) and, after the "#", a key made for this one time. The page seals what is typed there with that key and leaves
//! it for Foyer to collect, so the web page's server only ever holds something it cannot read. The answer ("signed in",
//! or what went wrong) goes back the same way. The other half of the sealing is in `setup-page/public/crypto.js`.

use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hkdf};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Where the set-up page lives, without a slash at the end. Installed copies go on asking there, so keep it working. (Empty: no
/// code is offered.)
const SETUP_URL: &str = "https://foyer-setup.admin-f13.workers.dev";

/// How long a code works. The page's server forgets it after the same time.
pub const LIFE: Duration = Duration::from_secs(10 * 60);

/// The set-up page's address. `FOYER_SETUP_URL` uses another one, for your own copy or for tests.
pub fn setup_url() -> Option<String> {
    let url = std::env::var("FOYER_SETUP_URL").unwrap_or_else(|_| SETUP_URL.to_string());
    let url = url.trim().trim_end_matches('/').to_string();
    // The page's code does the sealing, so it must arrive unchanged: https only, except from this very computer.
    (url.starts_with("https://") || url.starts_with("http://localhost:") || url.starts_with("http://127.0.0.1:")).then_some(url)
}

/// What the phone sends.
#[derive(Deserialize, Default, PartialEq, Clone)]
pub struct Setup {
    /// "server" (Emby or Jellyfin), "plex" or "connect" (Emby Connect).
    pub how: String,
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub pass: String,
    /// Overseerr or Jellyseerr; empty for none.
    #[serde(default)]
    pub seerr: String,
    /// The login for requests, if it is not the same one; empty when it is.
    #[serde(default)]
    pub seerr_user: String,
    #[serde(default)]
    pub seerr_pass: String,
}

/// What Foyer answers: `state` is "ok", "choose" (carry on in Foyer) or "error" (the phone can try again).
#[derive(Serialize)]
pub struct Answer {
    pub state: &'static str,
    pub text: String,
}

#[derive(Serialize, Deserialize)]
struct Sealed {
    #[serde(skip_serializing_if = "Option::is_none")]
    k: Option<String>,
    n: String,
    c: String,
}

/// One code, from being shown until it has been used or has run out.
pub struct Pair {
    url: String,
    secret: SecretKey,
    public: Vec<u8>,
    /// The phone's key and the two directions' keys, once a message has opened. Later messages must come from that phone.
    phone: Option<(String, LessSafeKey, LessSafeKey)>,
    http: reqwest::Client,
}

impl Pair {
    /// `url`: from `setup_url`.
    pub fn new(url: String) -> Option<Pair> {
        let mut bytes = [0u8; 32];
        // Nearly every 32 bytes are a key; the few that are not are drawn again.
        let secret = (0..8).find_map(|_| {
            SystemRandom::new().fill(&mut bytes).ok()?;
            SecretKey::from_slice(&bytes).ok()
        })?;
        let public = secret.public_key().to_encoded_point(false).as_bytes().to_vec();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().ok()?;
        Some(Pair { url, secret, public, phone: None, http })
    }

    /// The address in the QR code.
    pub fn link(&self) -> String {
        format!("{}/#{}", self.url, b64(&self.public))
    }

    /// The name of this code's place on the server. It says nothing about the key.
    fn id(&self) -> String {
        b64(&digest::digest(&digest::SHA256, &[b"foyer setup 1 id", self.public.as_slice()].concat()).as_ref()[..16])
    }

    fn api(&self, slot: &str) -> String {
        format!("{}/api/{}/{slot}", self.url, self.id())
    }

    /// Collects what the phone sent, if anything. Err: the page's server could not be reached.
    pub async fn collect(&mut self) -> Result<Option<Setup>, String> {
        let r = self.http.get(self.api("config")).send().await.map_err(|e| e.without_url().to_string())?;
        match r.status().as_u16() {
            200 => Ok(self.open(&r.text().await.map_err(|e| e.without_url().to_string())?)),
            204 => Ok(None),
            s => Err(format!("status {s}")),
        }
    }

    /// Answers the phone. Tries a few times: without an answer the person is left waiting.
    pub async fn answer(&self, a: &Answer) {
        let Some(body) = self.seal(a) else { return };
        for wait in [0, 1, 3] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let r = self.http.post(self.api("reply")).header("Content-Type", "application/json").body(body.clone()).send().await;
            if r.is_ok_and(|r| r.status().is_success()) {
                return;
            }
        }
        crate::log("phone set-up: could not answer the phone");
    }

    /// Opens a message from the phone; None if it was not sealed for this code, or by another phone than before.
    fn open(&mut self, text: &str) -> Option<Setup> {
        let m: Sealed = serde_json::from_str(text).ok()?;
        let k = m.k?;
        let read = |from: &LessSafeKey| -> Option<Setup> {
            let nonce = Nonce::try_assume_unique_for_key(&unb64(&m.n)?).ok()?;
            let mut data = unb64(&m.c)?;
            serde_json::from_slice(from.open_in_place(nonce, Aad::empty(), &mut data).ok()?).ok()
        };
        if let Some((known, from, _)) = &self.phone {
            return if *known == k { read(from) } else { None };
        }
        let theirs = unb64(&k)?;
        let shared = p256::ecdh::diffie_hellman(self.secret.to_nonzero_scalar(), PublicKey::from_sec1_bytes(&theirs).ok()?.as_affine());
        let base = hkdf::Salt::new(hkdf::HKDF_SHA256, &[self.public.as_slice(), &theirs].concat()).extract(shared.raw_secret_bytes());
        let key = |info: &str| base.expand(&[info.as_bytes()], &AES_256_GCM).ok().map(|o| LessSafeKey::new(UnboundKey::from(o)));
        let (from, to) = (key("foyer setup 1 to foyer")?, key("foyer setup 1 to phone")?);
        let setup = read(&from)?;
        self.phone = Some((k, from, to));
        Some(setup)
    }

    fn seal(&self, a: &Answer) -> Option<String> {
        let (_, _, to) = self.phone.as_ref()?;
        let mut n = [0u8; 12];
        SystemRandom::new().fill(&mut n).ok()?;
        let mut data = serde_json::to_vec(a).ok()?;
        to.seal_in_place_append_tag(Nonce::assume_unique_for_key(n), Aad::empty(), &mut data).ok()?;
        serde_json::to_string(&Sealed { k: None, n: b64(&n), c: b64(&data) }).ok()
    }
}

/// A QR code: its width in squares, light margin included, and for each square whether it is dark.
pub fn qr(text: &str) -> Option<(usize, Vec<bool>)> {
    const MARGIN: i32 = 4;
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Low).ok()?;
    let w = code.size() + 2 * MARGIN;
    Some((w as usize, (0..w * w).map(|i| code.get_module(i % w - MARGIN, i / w - MARGIN)).collect()))
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 as web addresses take it, without padding.
fn b64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..=c.len()).for_each(|i| out.push(DIGITS[(n >> (18 - 6 * i)) as usize & 63] as char));
    }
    out
}

fn unb64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for c in text.as_bytes().chunks(4) {
        if c.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for i in 0..4 {
            let v = match c.get(i) {
                Some(b) => DIGITS.iter().position(|d| d == b)? as u32,
                None => 0,
            };
            n = n << 6 | v;
        }
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_there_and_back() {
        for n in 0..70usize {
            let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + n) as u8).collect();
            assert_eq!(unb64(&b64(&bytes)).unwrap(), bytes);
        }
        assert_eq!(b64(&[251, 255, 254]), "-__-");
        assert_eq!(b64(b"fo"), "Zm8");
        for bad in ["a", "ab=", "a+bc", "é"] {
            assert!(unb64(bad).is_none(), "{bad}");
        }
    }

    /// What the page does (`crypto.js`), to test this end without a browser.
    fn phone(link: &str, json: &str) -> (String, LessSafeKey) {
        let theirs = unb64(link.split('#').nth(1).unwrap()).unwrap();
        let mine = Pair::new("https://x".into()).unwrap();
        let shared = p256::ecdh::diffie_hellman(mine.secret.to_nonzero_scalar(), PublicKey::from_sec1_bytes(&theirs).unwrap().as_affine());
        let base = hkdf::Salt::new(hkdf::HKDF_SHA256, &[theirs.as_slice(), &mine.public].concat()).extract(shared.raw_secret_bytes());
        let key = |info: &str| LessSafeKey::new(UnboundKey::from(base.expand(&[info.as_bytes()], &AES_256_GCM).unwrap()));
        let mut data = json.as_bytes().to_vec();
        key("foyer setup 1 to foyer").seal_in_place_append_tag(Nonce::assume_unique_for_key([7; 12]), Aad::empty(), &mut data).unwrap();
        (serde_json::to_string(&Sealed { k: Some(b64(&mine.public)), n: b64(&[7; 12]), c: b64(&data) }).unwrap(), key("foyer setup 1 to phone"))
    }

    #[test]
    fn a_phone_and_foyer_understand_each_other_and_nobody_else() {
        let mut p = Pair::new("https://setup.example".into()).unwrap();
        assert!(p.link().starts_with("https://setup.example/#") && p.id().len() == 22);
        assert!(p.seal(&Answer { state: "ok", text: String::new() }).is_none(), "nobody to answer yet");
        // Sealed for another code, changed on the way, or nonsense: ignored, and the code still works.
        let other = Pair::new("https://setup.example".into()).unwrap();
        let (wrong, _) = phone(&other.link(), r#"{"how":"server"}"#);
        assert!(p.open(&wrong).is_none() && p.open("nonsense").is_none() && p.open("{}").is_none());
        let (msg, back) = phone(&p.link(), r#"{"how":"server","server":"nas","user":"sam","pass":"pässword"}"#);
        let changed = msg.replacen("\"c\":\"", "\"c\":\"A", 1);
        assert!(p.open(&changed).is_none());
        let got = p.open(&msg).unwrap();
        assert_eq!((got.how.as_str(), got.server.as_str(), got.pass.as_str(), got.seerr.as_str()), ("server", "nas", "pässword", ""));
        assert!(got.seerr_user.is_empty() && got.seerr_pass.is_empty());
        let (own, _) = phone(&other.link(), r#"{"how":"plex","seerr":"r.example","seerr_user":"sam@example.com","seerr_pass":"other"}"#);
        let mut other = other;
        let own = other.open(&own).unwrap();
        assert_eq!((own.seerr_user.as_str(), own.seerr_pass.as_str()), ("sam@example.com", "other"));
        // The answer opens with the phone's key.
        let m: Sealed = serde_json::from_str(&p.seal(&Answer { state: "error", text: "Wrong password".into() }).unwrap()).unwrap();
        let mut data = unb64(&m.c).unwrap();
        let plain = back.open_in_place(Nonce::try_assume_unique_for_key(&unb64(&m.n).unwrap()).unwrap(), Aad::empty(), &mut data).unwrap();
        assert_eq!(plain, br#"{"state":"error","text":"Wrong password"}"#);
        // A second phone cannot take over once one has got through.
        let (second, _) = phone(&p.link(), r#"{"how":"plex"}"#);
        assert!(p.open(&second).is_none() && p.open(&msg).is_some());
    }

    #[test]
    fn a_code_has_a_light_margin_and_fits_the_link() {
        let p = Pair::new("https://foyer-setup.a-rather-long-account-name.workers.dev".into()).unwrap();
        let (w, dark) = qr(&p.link()).unwrap();
        assert!(dark.len() == w * w && w < 70, "{w}");
        assert!(dark[..w * 4].iter().all(|d| !d) && dark[w * 4 + 4], "four light rows, then the corner square");
    }
}
