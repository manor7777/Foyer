import { open } from "./crypto.js";
import { host, mark } from "./known.js";

const $ = (id) => document.getElementById(id);
const how = () => document.querySelector("input[name=how]:checked").value;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

let line = null;
try {
  line = await open(location.hash.slice(1));
} catch {
  // Not opened from a code.
}
$(line ? "form" : "nocode").hidden = false;
// Another code scanned into the same tab.
addEventListener("hashchange", () => location.reload());

function say(text, bad = false) {
  $("status").textContent = text;
  $("status").classList.toggle("bad", bad);
}

/** The server last asked about, and its requests site if the page's owner listed one. */
let known = { name: "", site: "" };
let asked = Promise.resolve();

async function ask(now) {
  try {
    const r = await fetch("/api/requests", { method: "POST", body: await mark(now.name), signal: AbortSignal.timeout(5000) });
    if (r.status === 200) now.site = (await r.json()).site;
  } catch {
    // Not found out: the address can still be typed, and Send asks again.
    now.name = "";
  }
}

/** Finds out whether the server's requests site is known, so nobody has to type it. */
async function look() {
  const name = how() === "server" ? host($("server").value) : "";
  if (name !== known.name) {
    known = { name, site: "" };
    asked = name ? ask(known) : Promise.resolve();
  }
  await asked;
  fit();
}
$("server").addEventListener("change", look);
// And while typing, after a short pause.
let pause;
$("server").addEventListener("input", () => {
  clearTimeout(pause);
  pause = setTimeout(look, 400);
});

function fit() {
  $("server-field").hidden = how() !== "server";
  const found = how() === "server" && !!known.site && !$("seerr").value.trim();
  $("more").hidden = how() === "connect" || found;
  $("known").hidden = !found;
  $("own-fields").hidden = !$("own").checked;
  $("user-label").textContent = how() === "server" ? "User name" : "Email or user name";
}
document.querySelectorAll("input[name=how]").forEach((r) => r.addEventListener("change", fit));
$("own").addEventListener("change", fit);
fit();

$("show").addEventListener("click", () => {
  const on = $("pass").type === "password";
  $("pass").type = on ? "text" : "password";
  $("show").textContent = on ? "Hide" : "Show";
  $("show").setAttribute("aria-pressed", on);
});

/** What is missing, if anything: marks it and puts the cursor there. */
function missing() {
  const need = [...(how() === "server" ? [["server", "Enter your server's address."]] : []), ["user", "Enter your user name."]];
  const own = !$("more").hidden && $("seerr").value.trim() && $("own").checked;
  if (own) need.push(["seerr-user", "Enter your user name or email for requests."]);
  for (const id of ["server", "user", "seerr-user"]) $(id).removeAttribute("aria-invalid");
  const gap = need.find(([id]) => !$(id).value.trim());
  if (gap) {
    if (gap[0] === "seerr-user") $("more").open = true;
    $(gap[0]).setAttribute("aria-invalid", "true");
    $(gap[0]).focus();
  }
  return gap?.[1];
}

/** Foyer's answer, or null if it has not said anything for a while. */
async function answer() {
  for (const until = Date.now() + 75_000; Date.now() < until; await wait(2000)) {
    try {
      const r = await fetch(`/api/${line.id}/reply`, { cache: "no-store" });
      if (r.status === 200) return await line.unseal(await r.text());
    } catch {
      // A phone changing networks: ask again.
    }
  }
  return null;
}

function finish(title, text) {
  $("pass").value = $("seerr-pass").value = "";
  $("form").hidden = true;
  $("done-title").textContent = title;
  $("done-text").textContent = text;
  $("done").hidden = false;
  $("done-title").focus();
}

$("form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const gap = missing();
  if (gap) return say(gap, true);
  $("send").disabled = true;
  say("Sending…");
  try {
    await look();
    const typed = $("seerr").value.trim();
    const body = await line.seal({
      how: how(),
      server: how() === "server" ? $("server").value.trim() : "",
      user: $("user").value.trim(),
      pass: $("pass").value,
      seerr: how() === "connect" ? "" : typed || (how() === "server" ? known.site : ""),
      ...(typed && $("own").checked ? { seerr_user: $("seerr-user").value.trim(), seerr_pass: $("seerr-pass").value } : {}),
    });
    // An answer to an earlier try that came too late must not be taken for this one's.
    await fetch(`/api/${line.id}/reply`, { cache: "no-store" });
    const r = await fetch(`/api/${line.id}/config`, { method: "POST", headers: { "Content-Type": "application/json" }, body });
    if (r.status === 429) return say("Too many tries. Wait a minute, or show a new code in Foyer.", true);
    if (r.status === 413) return say("That's too long. Check what you typed.", true);
    if (!r.ok) throw new Error(r.status);
    say("Sent. Foyer is signing in…");
    const a = await answer();
    if (!a) say("Foyer didn't answer. Is the code still showing? If not, show a new one and scan it.", true);
    else if (a.state === "ok") finish("Signed in", a.text || "Foyer is ready on your other screen. You can close this page.");
    else if (a.state === "choose") finish("Nearly there", a.text);
    else say(a.text || "That didn't work. Check your details and try again.", true);
  } catch {
    say("Couldn't send it. Check this phone's connection and try again.", true);
  } finally {
    $("send").disabled = false;
  }
});
