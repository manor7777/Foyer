// The sealing, shared with crates/core/src/pair.rs: ECDH on P-256, HKDF-SHA-256, AES-256-GCM. The code's key comes in the
// address after "#"; a fresh key is made here for each visit. Each direction has its own key.
const enc = new TextEncoder();
const curve = { name: "ECDH", namedCurve: "P-256" };

export const b64 = (bytes) => btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
export const unb64 = (text) => Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));

function join(...parts) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  parts.reduce((at, p) => (out.set(p, at), at + p.length), 0);
  return out;
}

/** The two ends of one set-up, from the key in the QR code. Throws if that is not a key. */
export async function open(code) {
  const theirs = unb64(code);
  const key = await crypto.subtle.importKey("raw", theirs, curve, false, []);
  const own = await crypto.subtle.generateKey(curve, false, ["deriveBits"]);
  const mine = new Uint8Array(await crypto.subtle.exportKey("raw", own.publicKey));
  const secret = await crypto.subtle.deriveBits({ name: "ECDH", public: key }, own.privateKey, 256);
  const base = await crypto.subtle.importKey("raw", secret, "HKDF", false, ["deriveKey"]);
  const derive = (info, use) =>
    crypto.subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt: join(theirs, mine), info: enc.encode(info) }, base, { name: "AES-GCM", length: 256 }, false, [use]);
  const [out, back] = await Promise.all([derive("foyer setup 1 to foyer", "encrypt"), derive("foyer setup 1 to phone", "decrypt")]);
  const hash = await crypto.subtle.digest("SHA-256", join(enc.encode("foyer setup 1 id"), theirs));
  return {
    id: b64(new Uint8Array(hash).slice(0, 16)),
    async seal(value) {
      const iv = crypto.getRandomValues(new Uint8Array(12));
      const c = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, out, enc.encode(JSON.stringify(value)));
      return JSON.stringify({ k: b64(mine), n: b64(iv), c: b64(c) });
    },
    async unseal(text) {
      const m = JSON.parse(text);
      const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv: unb64(m.n) }, back, unb64(m.c));
      return JSON.parse(new TextDecoder().decode(plain));
    },
  };
}
