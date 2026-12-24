"use strict";
// The page a phone opens. It has no address outside this PC in it.
const $ = id => document.getElementById(id);
const PART = 8 * 1024 * 1024;
let version = null, wake = null, tried = false;

function show(view) {
  for (const v of ["pair", "waiting", "lost", "app"]) $(v).hidden = v !== view;
  $("menu").hidden = view !== "app";
  const s = $("status");
  s.className = view === "app" ? "on" : "";
  s.textContent = { app: "Connected", pair: "Not connected", waiting: "Waiting for your PC", lost: "No connection" }[view];
}

let toastTimer;
function toast(t) {
  $("toast").textContent = t;
  $("toast").classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $("toast").classList.remove("show"), 2600);
}

function size(n) {
  if (n < 1000) return n + " B";
  const u = ["KB", "MB", "GB", "TB"];
  let i = 0;
  n /= 1024;
  while (n >= 999.5 && i < 3) { n /= 1024; i++; }
  return (n < 9.95 ? n.toFixed(1) : Math.round(n)) + " " + u[i];
}

const sleep = ms => new Promise(r => setTimeout(r, ms));

// Every answer is JSON; a lost connection gives status 0.
async function call(path, body, opt = {}) {
  const limit = new AbortController();
  const t = setTimeout(() => limit.abort(), opt.timeout || 30000);
  try {
    const r = await fetch("/api/" + path, {
      method: body === undefined ? "GET" : "POST",
      headers: body === undefined ? {} : { "X-SendForge": "1", "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: limit.signal, cache: "no-store", credentials: "same-origin",
    });
    return { status: r.status, data: await r.json().catch(() => ({})) };
  } catch (e) {
    return { status: 0, data: {} };
  } finally {
    clearTimeout(t);
  }
}

// ---- Connecting -----------------------------------------------------------

function phoneName() {
  const a = navigator.userAgent;
  if (/iPhone/.test(a)) return "iPhone";
  if (/iPad/.test(a) || (/Macintosh/.test(a) && navigator.maxTouchPoints > 1)) return "iPad";
  const m = /Android[^;)]*;\s*([^;)]+?)(?:\s+Build|[;)])/.exec(a);
  if (m && m[1].length > 1 && !/^(K|wv|Mobile|U)$/.test(m[1])) return m[1].slice(0, 30);
  if (/Android/.test(a)) return "Android phone";
  if (/Windows/.test(a)) return "Windows PC";
  if (/Macintosh/.test(a)) return "Mac";
  if (/Linux/.test(a)) return "Linux PC";
  return "Phone";
}

async function pair(what) {
  const r = await call("pair", { ...what, name: phoneName() });
  const say = {
    0: "The PC did not answer. Is SendForge still open there?",
    401: "This code is no longer valid. Scan the one on the PC again.",
    403: "These digits are not right. Look at the PC again.",
    429: "Too many wrong tries. The PC shows new digits; wait half a minute.",
  };
  $("pairerror").textContent = r.status === 200 ? "" : say[r.status] || "That did not work. Please try again.";
  return r.status === 200;
}

$("codeform").addEventListener("submit", async e => {
  e.preventDefault();
  if (await pair({ code: $("code").value })) { $("code").value = ""; start(); }
});

// The key from the QR code; it is taken out of the address bar and history.
async function fromCode() {
  const key = decodeURIComponent(location.hash.slice(1));
  if (!key) return;
  history.replaceState(null, "", "/");
  await pair({ key });
}
addEventListener("hashchange", async () => { await fromCode(); start(); });

let round = 0;
async function start() {
  const mine = ++round;
  version = null;
  let failures = 0;
  while (mine === round) {
    const r = await call(version === null ? "state" : "state?v=" + version, undefined, { timeout: 28000 });
    if (mine !== round) return;
    if (r.status === 401) { version = null; show("pair"); return; }
    if (r.status !== 200) {
      if (++failures > 1) {
        // Files that go on by themselves stay in view.
        if (busy() && !$("app").hidden) { $("status").className = ""; $("status").textContent = "No connection. Trying again…"; }
        else show("lost");
      }
      version = null;
      await sleep(Math.min(5000, 700 * failures));
      continue;
    }
    failures = 0;
    version = r.data.v;
    render(r.data);
  }
}
// Phones stop pages in the background; look again as soon as it is back.
document.addEventListener("visibilitychange", () => { if (!document.hidden && $("pair").hidden) start(); });

// ---- From the PC -------------------------------------------------------------

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function link(text, href, download) {
  const a = el("a", "button", text);
  a.href = href;
  if (download) a.setAttribute("download", download);
  return a;
}

function copy(text) {
  // The modern way needs a secure page, which a PC at home cannot offer.
  const t = el("textarea");
  t.value = text;
  t.style.position = "fixed";
  t.style.opacity = "0";
  document.body.append(t);
  t.select();
  t.setSelectionRange(0, text.length);
  let ok = false;
  try { ok = document.execCommand("copy"); } catch (e) { /* said below */ }
  t.remove();
  toast(ok ? "Copied" : "Hold the text with your finger to copy it.");
}

function ending(name) {
  const i = name.lastIndexOf(".");
  return i > 0 ? name.slice(i + 1, i + 5) : "file";
}

function item(x) {
  const li = el("li");
  if (x.type === "text") {
    li.className = "text";
    const b = el("div", "info textbody", x.text);
    b.dir = "auto";
    const acts = el("div", "acts");
    const c = el("button", "", "Copy");
    c.onclick = () => copy(x.text);
    acts.append(c);
    if (/^https?:\/\/\S+$/i.test(x.text.trim())) {
      const a = link("Open", x.text.trim());
      a.target = "_blank";
      a.rel = "noopener noreferrer";
      acts.append(a);
    }
    li.append(b, acts);
    return li;
  }
  const url = (x.type === "folder" ? "/api/zip/" : "/api/file/") + x.id;
  let pic;
  if (x.thumb) {
    pic = el("img", "pic");
    pic.loading = "lazy";
    pic.alt = "";
    pic.src = "/api/thumb/" + x.id;
    pic.onerror = () => pic.replaceWith(el("div", "pic", ending(x.name)));
  } else {
    pic = el("div", "pic", x.type === "folder" ? "Folder" : ending(x.name));
  }
  if (x.view) {
    const a = el("a");
    a.href = url + "?view=1";
    a.target = "_blank";
    a.setAttribute("aria-label", "Look at " + x.name);
    a.append(pic);
    pic = a;
  }
  const info = el("div", "info");
  const n = el("div", "name", x.name);
  n.dir = "auto";
  const about = x.type === "folder"
    ? (x.files === null || x.files === undefined ? "Counting…" : x.files + (x.files === 1 ? " file, " : " files, ") + size(x.size) + ", as ZIP")
    : size(x.size);
  info.append(n, el("div", "sub", about));
  const d = link("Save", url, x.type === "folder" ? x.name + ".zip" : x.name);
  d.setAttribute("aria-label", "Save " + x.name);
  li.append(pic, info, d);
  return li;
}

let shown = "";
function render(s) {
  $("pc").textContent = s.pc;
  document.title = s.pc + " · SendForge";
  if (!s.allowed) return show("waiting");
  show("app");
  if (!$("options").open) $("myname").value = s.name;
  const now = JSON.stringify(s.items);
  if (now === shown) return;
  shown = now;
  // Newest first: that is what one is looking for.
  $("items").replaceChildren(...s.items.slice().reverse().map(item));
  $("none").hidden = s.items.length > 0;
  $("all").hidden = s.items.filter(i => i.type !== "text").length < 2;
}

// ---- To the PC -----------------------------------------------------------------

const queue = [];
let running = 0;
const active = q => ["wait", "send", "pause"].includes(q.state);
const busy = () => queue.some(active);

function add(files) {
  for (const f of files) {
    const q = { file: f, name: f.webkitRelativePath || f.name || "file", sent: 0, state: "wait", id: null };
    q.li = el("li");
    const info = el("div", "info");
    const n = el("div", "name", f.name || "file");
    n.dir = "auto";
    q.sub = el("div", "sub");
    const bar = el("div", "bar");
    q.bar = el("i");
    bar.append(q.bar);
    info.append(n, q.sub, bar);
    q.button = el("button", "quiet", "✕");
    q.button.setAttribute("aria-label", "Cancel " + f.name);
    q.button.onclick = () => act(q);
    q.li.append(info, q.button);
    queue.push(q);
    $("queue").append(q.li);
    draw(q);
  }
  next();
}

function act(q) {
  if (q.state === "failed") { q.state = "wait"; q.sent = 0; q.id = null; draw(q); next(); return; }
  const id = q.id;
  q.state = "gone";
  if (q.xhr) q.xhr.abort();
  if (id) call("cancel/" + id, {});
  queue.splice(queue.indexOf(q), 1);
  q.li.remove();
  total();
}

function draw(q) {
  const p = q.file.size ? q.sent / q.file.size : q.state === "done" ? 1 : 0;
  q.bar.style.width = (p * 100).toFixed(1) + "%";
  q.sub.className = "sub" + (q.state === "done" ? " good" : q.state === "failed" ? " bad" : "");
  q.sub.textContent = {
    wait: size(q.file.size) + ", waiting",
    send: size(q.sent) + " of " + size(q.file.size),
    pause: "Connection lost. Trying again…",
    done: "Sent, " + size(q.file.size),
    failed: q.why,
  }[q.state] || "";
  q.button.hidden = q.state === "done";
  if (q.state === "failed") { q.button.textContent = "Try again"; q.button.setAttribute("aria-label", "Try again: " + q.name); }
  else { q.button.textContent = "✕"; q.button.setAttribute("aria-label", "Cancel " + q.name); }
  total();
}

function total() {
  $("sending").hidden = queue.length === 0;
  const all = queue.reduce((a, q) => a + q.file.size, 0), sent = queue.reduce((a, q) => a + (q.state === "done" ? q.file.size : q.sent), 0);
  const left = queue.filter(active).length;
  const bad = queue.filter(q => q.state === "failed").length;
  $("allbar").style.width = (all ? sent / all * 100 : left ? 0 : 100).toFixed(1) + "%";
  $("sendtitle").textContent = left ? "Sending " + (queue.length - left - bad + 1) + " of " + queue.length
    : bad ? bad + (bad === 1 ? " file was" : " files were") + " not sent" : queue.length === 1 ? "Sent" : "All " + queue.length + " sent";
  $("keep").hidden = !left;
  $("clear").hidden = !!left;
  if (left) stayOn(); else if (wake) { wake.release().catch(() => { }); wake = null; }
}

async function stayOn() {
  // Works only where the browser allows it on such a page.
  if (wake || !navigator.wakeLock) return;
  try { wake = await navigator.wakeLock.request("screen"); wake.addEventListener("release", () => wake = null); } catch (e) { wake = null; }
}

$("clear").onclick = () => {
  for (const q of queue.splice(0)) q.li.remove();
  total();
};

function next() {
  // Two at once: small photos go faster, and videos do not hold up all.
  while (running < 2) {
    const q = queue.find(q => q.state === "wait");
    if (!q) return;
    q.state = "send";
    running++;
    send(q).finally(() => { running--; next(); });
  }
}

function fail(q, why) { if (q.state !== "gone") { q.state = "failed"; q.why = why; draw(q); } }

function put(q, from, to) {
  return new Promise(done => {
    const x = new XMLHttpRequest();
    q.xhr = x;
    x.open("PUT", "/api/upload/" + q.id + "?offset=" + from);
    x.setRequestHeader("X-SendForge", "1");
    x.setRequestHeader("Content-Type", "application/octet-stream");
    let last = Date.now();
    // A connection that is silent for long is dead, whatever the phone says.
    const watch = setInterval(() => { if (Date.now() - last > 25000) x.abort(); }, 2000);
    x.upload.onprogress = e => { last = Date.now(); if (q.state !== "gone") { q.state = "send"; q.sent = from + e.loaded; draw(q); } };
    x.onloadend = () => {
      clearInterval(watch);
      q.xhr = null;
      let data = {};
      try { data = JSON.parse(x.responseText); } catch (e) { /* no answer */ }
      done({ status: x.status, data });
    };
    x.send(q.file.slice(from, to));
  });
}

async function send(q) {
  let lost = 0;
  const wait = async () => {
    if (q.state === "gone") return false;
    // About half an hour, as long as the PC keeps the first part.
    if (++lost > 360) { fail(q, "The PC did not answer any more."); return false; }
    q.state = "pause";
    draw(q);
    await sleep(Math.min(5000, 500 * lost));
    return q.state !== "gone";
  };
  // A phone may refuse to read a file, for example one that is only in its cloud.
  try { if (q.file.size) await q.file.slice(0, 1).arrayBuffer(); } catch (e) { return fail(q, "The phone does not let the browser read this file."); }
  while (!q.id) {
    const r = await call("upload", { name: q.name, size: q.file.size, modified: q.file.lastModified || null });
    if (q.state === "gone") { if (r.data.id) call("cancel/" + r.data.id, {}); return; }
    if (r.status === 200) {
      q.id = r.data.id;
      if (r.data.complete) return finish(q);
    } else if (r.status === 0) { if (!await wait()) return; }
    else if (r.status === 401) { fail(q, "This phone is no longer connected."); start(); return; }
    else return fail(q, r.data.text || "The PC did not take this file.");
  }
  let at = 0;
  while (q.state !== "gone") {
    const r = await put(q, at, Math.min(at + PART, q.file.size));
    if (q.state === "gone") return;
    if (r.status === 200) {
      lost = 0;
      at = r.data.done;
      q.sent = at;
      if (r.data.complete) return finish(q);
      q.state = "send";
      draw(q);
    } else if (r.status === 409 && r.data.done !== undefined) {
      at = r.data.done;
    } else if (r.status === 0 || r.status === 409 || r.status === 503) {
      if (!await wait()) return;
      const s = await call("upload/" + q.id);
      if (s.status === 200) {
        // It may be complete, with only the answer lost on the way.
        if (s.data.complete) return finish(q);
        at = s.data.done;
        q.sent = at;
      } else if (s.status === 410) return fail(q, "The PC stopped this file.");
      else if (s.status === 401) { fail(q, "This phone is no longer connected."); start(); return; }
    } else if (r.status === 401) { fail(q, "This phone is no longer connected."); start(); return; }
    else return fail(q, r.data.text || "The PC stopped this file.");
  }
}

function finish(q) { q.state = "done"; q.sent = q.file.size; draw(q); if (!busy()) toast("Sent to " + $("pc").textContent); }

for (const [b, i] of [["pick", "files"], ["camera", "shot"], ["folder", "dir"]]) {
  $(b).onclick = () => $(i).click();
  $(i).addEventListener("change", () => { add([...$(i).files]); $(i).value = ""; });
}
$("folder").hidden = !("webkitdirectory" in $("dir")) || /iPhone|iPad/.test(navigator.userAgent);
$("camera").hidden = !navigator.maxTouchPoints;
addEventListener("beforeunload", e => { if (busy()) e.preventDefault(); });
// From another computer files can also be dropped on the page.
addEventListener("dragover", e => e.preventDefault());
addEventListener("drop", e => { e.preventDefault(); if (!$("app").hidden && e.dataTransfer.files.length) add([...e.dataTransfer.files]); });

$("write").onclick = () => { $("textform").hidden = false; $("text").focus(); };
$("textcancel").onclick = () => { $("textform").hidden = true; };
$("textform").addEventListener("submit", async e => {
  e.preventDefault();
  const t = $("text").value;
  if (!t.trim()) return;
  const r = await call("text", { text: t });
  if (r.status === 200) { $("text").value = ""; $("textform").hidden = true; toast("Sent to " + $("pc").textContent); }
  else toast(r.data.text || "That did not work. Is the PC still there?");
});

$("menu").onclick = () => $("options").showModal();
$("options").addEventListener("close", async () => {
  const v = $("options").returnValue;
  $("options").returnValue = "";
  if (v === "save") await call("name", { name: $("myname").value });
  if (v === "leave") { await call("leave", {}); start(); }
});

(async () => { await fromCode(); start(); })();
