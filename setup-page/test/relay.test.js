// Runs the real Worker locally and talks to it the way a phone and Foyer do.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { unstable_startWorker } from "wrangler";
import { b64, open, unb64 } from "../public/crypto.js";

let worker, base;
before(async () => {
  worker = await unstable_startWorker({ config: "wrangler.jsonc", dev: { server: { port: 0 }, inspector: false, logLevel: "error", persist: false } });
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
