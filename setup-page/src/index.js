// Passes a sealed message from the phone that scanned the QR code to the Foyer that showed it, and the answer back.
// Everything here is encrypted between those two (see crates/core/src/pair.rs and public/app.js); the key is only in the
// QR code, in the part of the address after "#", which browsers never send. Messages are deleted once collected.
import { DurableObject } from "cloudflare:workers";
import { host, mark } from "../public/known.js";

const LIFE = 10 * 60 * 1000;
const MOST = 4096; // bytes in a message
const POSTS = 40; // messages per QR code

export class Mailbox extends DurableObject {
  /** Leaves a message, in place of one not collected yet. */
  async leave(slot, text) {
    const posts = ((await this.ctx.storage.get("posts")) ?? 0) + 1;
    if (posts > POSTS) return false;
    if (posts === 1) await this.ctx.storage.setAlarm(Date.now() + LIFE);
    await this.ctx.storage.put({ posts, [slot]: text });
    return true;
  }

  /** Takes the message out, if there is one. */
  async collect(slot) {
    const text = await this.ctx.storage.get(slot);
    if (text !== undefined) await this.ctx.storage.delete(slot);
    return text ?? null;
  }

  async alarm() {
    await this.ctx.storage.deleteAll();
  }
}

const reply = (status, body = null) =>
  new Response(body, {
    status,
    headers: { "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff", ...(body ? { "Content-Type": "application/json" } : {}) },
  });

/** The body as text, or null once it is longer than `most` bytes. */
async function read(request, most) {
  if (!request.body) return "";
  const chunks = [];
  let size = 0;
  for await (const chunk of request.body) {
    size += chunk.byteLength;
    if (size > most) return null;
    chunks.push(chunk);
  }
  return new TextDecoder().decode(await new Blob(chunks).arrayBuffer());
}

/** Only what the two ends send: up to three short base64url strings. */
function sealed(text) {
  try {
    const m = JSON.parse(text);
    const ok = (v) => typeof v === "string" && /^[A-Za-z0-9_-]+$/.test(v);
    if (!ok(m.n) || !ok(m.c) || (m.k !== undefined && !ok(m.k))) return null;
    return JSON.stringify({ k: m.k, n: m.n, c: m.c });
  } catch {
    return null;
  }
}

/** The requests site listed for a server in REQUESTS ("server = requests site", one per line or with commas between), or null. */
async function requestsFor(list, wanted) {
  for (const line of (list ?? "").split(/[\n,]/)) {
    const at = line.indexOf("=");
    const name = at > 0 ? host(line.slice(0, at)) : "";
    const site = line.slice(at + 1).trim();
    if (name && site && (await mark(name)) === wanted) return site;
  }
  return null;
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    // config: from the phone to Foyer. reply: from Foyer to the phone.
    const m = url.pathname.match(/^\/api\/([A-Za-z0-9_-]{22})\/(config|reply)$/);
    const asking = url.pathname === "/api/requests";
    if (!m && !asking) return reply(404);
    const origin = request.headers.get("Origin");
    if (origin && origin !== url.origin) return reply(403);
    const who = request.headers.get("CF-Connecting-IP") ?? "local";
    if (env.LIMIT && !(await env.LIMIT.limit({ key: who })).success) return reply(429);

    // Which requests site goes with a server? Only answers someone who already knows the server's name.
    if (asking) {
      if (request.method !== "POST") return reply(405);
      const site = await requestsFor(env.REQUESTS, await read(request, 100));
      return site ? reply(200, JSON.stringify({ site })) : reply(204);
    }

    const [, id, slot] = m;
    const box = env.MAILBOX.get(env.MAILBOX.idFromName(id));
    if (request.method === "GET") {
      const text = await box.collect(slot);
      return text === null ? reply(204) : reply(200, text);
    }
    if (request.method === "POST") {
      const body = await read(request, MOST);
      if (body === null) return reply(413);
      const text = sealed(body);
      if (!text) return reply(400);
      return reply((await box.leave(slot, text)) ? 204 : 429);
    }
    return reply(405);
  },
};
