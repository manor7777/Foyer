// Runs the real Worker locally and talks to it the way a phone and Foyer do.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { unstable_startWorker } from "wrangler";
import { b64, open, unb64 } from "../public/crypto.js";
import { host, mark } from "../public/known.js";

const LIST = "https://Media.example.com:8096 = https://ask.example.com/?a=b, nonsense\n192.168.1.10=http://192.168.1.10:5055\nempty.example =";
let worker, base;
before(async () => {
  worker = await unstable_startWorker({ config: "wrangler.jsonc", bindings: { REQUESTS: { type: "plain_text", value: LIST } }, dev: { server: { port: 0 }, inspector: false, logLevel: "error", persist: false } });
  base = (await worker.url).origin;
});
after(() => worker?.dispose());

const id = () => b64(crypto.getRandomValues(new Uint8Array(16)));
const post = (path, body, headers = {}) => fetch(base + path, { method: "POST", body, headers });
const msg = JSON.stringify({ k: "aa", n: "bb", c: "cc" });

test("a message is handed over once, and only to its own code", async () => {
  const [a, b] = [id(), id()];
  assert.equal((await fetch(`${base}/api/${a}/config`)).status, 204);
  assert.equal((await post(`/api/${a}/config`, msg)).status, 204);
  assert.equal((await fetch(`${base}/api/${b}/config`)).status, 204);
  assert.equal((await fetch(`${base}/api/${a}/reply`)).status, 204);
  const r = await fetch(`${base}/api/${a}/config`);
  assert.equal(r.status, 200);
  assert.equal(r.headers.get("cache-control"), "no-store");
  assert.equal(await r.text(), msg);
  assert.equal((await fetch(`${base}/api/${a}/config`)).status, 204);
});

test("anything else is refused", async () => {
  const a = id();
  assert.equal((await post(`/api/${a}/config`, "x".repeat(5000))).status, 413);
  assert.equal((await post(`/api/${a}/config`, "hello")).status, 400);
  assert.equal((await post(`/api/${a}/config`, '{"n":"<b>","c":"a"}')).status, 400);
  assert.equal((await post(`/api/${a}/other`, msg)).status, 404);
  assert.equal((await post(`/api/short/config`, msg)).status, 404);
  assert.equal((await fetch(`${base}/api/${a}/config`, { method: "DELETE" })).status, 405);
  assert.equal((await post(`/api/${a}/config`, msg, { Origin: "https://elsewhere.example" })).status, 403);
});

test("a code takes a limited number of messages", async () => {
  const a = id();
  const all = [];
  for (let i = 0; i < 41; i++) all.push((await post(`/api/${a}/config`, msg)).status);
  assert.deepEqual([all[39], all[40]], [204, 429]);
});

test("the page comes with its protections", async () => {
  const r = await fetch(base + "/");
  assert.match(await r.text(), /Set up Foyer/);
  assert.match(r.headers.get("content-security-policy"), /default-src 'none'/);
  assert.equal(r.headers.get("referrer-policy"), "no-referrer");
});

test("a key that is not one is not accepted", async () => {
  for (const bad of ["", "abc", "!!"]) await assert.rejects(open(bad));
  assert.deepEqual([...unb64(b64(new Uint8Array([251, 255, 254])))], [251, 255, 254]);
});

test("a listed server's requests site is found, however the server is typed", async () => {
  const ask = async (text) => {
    const r = await post("/api/requests", await mark(host(text)));
    return r.status === 200 ? (await r.json()).site : r.status;
  };
  for (const typed of ["media.example.com", " https://MEDIA.example.com/web/ ", "media.example.com:443", "http://media.example.com.:8096"])
    assert.equal(await ask(typed), "https://ask.example.com/?a=b", typed);
  assert.equal(await ask("192.168.1.10:8096"), "http://192.168.1.10:5055");
  for (const other of ["example.com", "xmedia.example.com", "nonsense", "empty.example", ""]) assert.equal(await ask(other), 204, other);
});

test("the list is not given away", async () => {
  for (const body of ["media.example.com", "", "=", "x".repeat(500)]) {
    const r = await post("/api/requests", body);
    assert.deepEqual([r.status, await r.text()], [204, ""]);
  }
  assert.equal((await fetch(`${base}/api/requests`)).status, 405);
  assert.equal((await post("/api/requests", await mark("media.example.com"), { Origin: "https://elsewhere.example" })).status, 403);
});
