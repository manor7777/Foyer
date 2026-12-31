// Servers whose requests site is already known (the REQUESTS setting, see README.md). Used by the page and the Worker.
import { b64 } from "./crypto.js";

/** Just the name in a server's address, however it was typed: "https://Emby.example.com:8096/web" is emby.example.com. */
export function host(address) {
  const text = address.trim();
  try {
    return new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : `http://${text}`).hostname.replace(/\.$/, "");
  } catch {
    return "";
  }
}

/** What the page sends in place of the name, so the name itself is not sent or logged. */
export async function mark(name) {
  return b64(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`foyer requests 1 ${name}`))));
}
