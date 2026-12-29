/* AsciiLive – Galerie: Fokus-Modus und „Handy und PC verbinden“. */
(function () {
  "use strict";
  const G = window.AsciiGallery, { state, t, send, byId } = G, $ = (id) => document.getElementById(id), C = window.AsciiConnect;
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
  const box = $("moreModal"), card = $("moreCard");
  function dialog(title, ...body) { card.textContent = ""; const h = el("h2", "", title); h.id = "moreTitle"; card.append(h, ...body); card.scrollTop = 0; box.hidden = false; const f = card.querySelector(".primary, input, button"); if (f) f.focus({ preventScroll: true }); }
  function close() { box.hidden = true; clearInterval(tick); tick = 0; }
  const button = (cls, text, fn) => { const b = el("button", "btn" + (cls ? " " + cls : ""), text); b.type = "button"; b.addEventListener("click", fn); return b; }, foot = (...b) => { const f = el("div", "modal-foot"); f.append(...b); return f; };
  box.addEventListener("pointerdown", (e) => { if (e.target === box) close(); });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape" && !box.hidden) { e.stopImmediatePropagation(); close(); } }, true);

  // ------------------------------------------------------------------ Fokus-Modus: gespeichert ist nur der Startzeitpunkt, den Rest rechnen Galerie, App und Wallpaper daraus
  let tick = 0, chip = 0;
  function phase() {
    const f = state.settings.focus; if (!f || !f.start) return null; const w = f.work * 60, r = f.rest * 60, e = Math.max(0, (f.held || Date.now() - f.start) / 1000), at = e % (w + r), work = at < w, left = Math.ceil(work ? w - at : w + r - at);
    return { work, held: !!f.held, round: Math.floor(e / (w + r)) + 1, done: work ? at / w : (at - w) / r, text: String(Math.floor(left / 60)).padStart(2, "0") + ":" + String(left % 60).padStart(2, "0") };
  }
  function set(f) { state.settings.focus = f; send("setting", { key: "focus", value: f }); renderChip(); }
  function renderChip() { const p = phase(); $("focusTime").textContent = p ? p.text : ""; $("focusBtn").title = t("focus"); $("focusBtn").setAttribute("aria-label", t("focus")); $("focusBtn").classList.toggle("on", !!p); clearInterval(chip); if (p && !p.held) chip = setInterval(() => { const q = phase(); if (q) $("focusTime").textContent = q.text; else renderChip(); }, 1000); }
  function choose(label, list, key) {
    const r = el("div", "pick"), row = el("div", "segmented"); r.append(el("div", "pick-label", label), row);
    for (const m of list) { const b = el("button", state.settings[key] === m ? "active" : "", t("minutes", m)); b.type = "button"; b.addEventListener("click", () => { row.querySelectorAll(".active").forEach((x) => x.classList.remove("active")); b.classList.add("active"); state.settings[key] = m; send("setting", { key, value: m }); }); row.append(b); } return r;
  }
  function focusDialog() {
    clearInterval(tick); const p = phase(), f = state.settings.focus;
    if (!p) { dialog(t("focus"), el("p", "", t("focusSub")), choose(t("focusWork"), [15, 25, 45, 60, 90], "focusWork"), choose(t("focusRest"), [3, 5, 10, 15, 20], "focusRest"), foot(button("", t("edCancel"), close), button("primary", t("focusStart"), () => { set({ start: Date.now(), work: state.settings.focusWork || 25, rest: state.settings.focusRest || 5 }); focusDialog(); }))); return; }
    const label = el("div", "focus-state"), big = el("div", "focus-big"), bar = el("div", "import-bar"), fill = el("i"); bar.append(fill);
    const paint = () => { const q = phase(); if (!q) return; label.textContent = t(q.work ? "focusWork" : "focusRest") + " · " + t("focusRound", q.round); big.textContent = q.text; big.classList.toggle("held", q.held); fill.style.width = q.done * 100 + "%"; };
    dialog(t("focus"), label, big, bar, foot(button("", t("focusStop"), () => { set(null); focusDialog(); }), button("primary", t(p.held ? "focusGo" : "focusHold"), () => { set(f.held ? { start: Date.now() - f.held, work: f.work, rest: f.rest } : { start: f.start, work: f.work, rest: f.rest, held: Date.now() - f.start }); focusDialog(); })));
    paint(); if (!p.held) tick = setInterval(paint, 500);
  }

  // ------------------------------------------------------------------ Verbinden. Favoriten vom Handy sind hier die Playlist
  const plain = (id) => (id && id.startsWith("builtin/") ? id.slice(8) : ""), manifest = (i) => { const w = byId("builtin/" + i); return w ? w.manifest : null; };
  const THEMES = { amber: "#ffb020", green: "#37ff6b", ice: "#6cc8ff", rose: "#ff6fa8", violet: "#a988ff", mono: "#dcdce2" };
  function copy(text) { const i = el("textarea"); i.value = text; i.style.cssText = "position:fixed;opacity:0"; card.append(i); i.select(); let ok = false; try { ok = document.execCommand("copy"); } catch (e) { /* gesperrt */ } i.remove(); G.toast(ok ? t("linkCopied") : text); }
  async function linkDialog() {
    const values = {}; for (const w of state.wallpapers) { const i = plain(w.id), v = G.diffValues(w); if (i && Object.keys(v).length) values[i] = v; }
    const th = state.settings.colorTheme || "", s = { wx: !!state.settings.weatherAll, work: state.settings.focusWork, rest: state.settings.focusRest }; if (th !== "accent") s.theme = THEMES[th] || th; if (state.settings.depth > 0) s.depth = +state.settings.depth;
    const { url, cut } = await C.pack({ favs: state.playlist.items.map(plain).filter(Boolean), current: plain((state.monitors.find((m) => m.wallpaper) || {}).wallpaper), values: C.own(values, manifest), settings: s }, 1300);
    const pic = el("canvas", "qr"), inp = el("input", "link-in"), bad = el("p", "link-bad", t("linkBad")); C.draw(pic, url, 720); pic.setAttribute("role", "img"); pic.setAttribute("aria-label", "QR"); inp.type = "text"; inp.placeholder = "https://…"; inp.setAttribute("aria-label", t("linkPaste")); bad.hidden = true;
    const look = async () => { const d = await C.unpack(inp.value); if (d) take(d); else bad.hidden = false; }; inp.addEventListener("input", () => { bad.hidden = true; }); inp.addEventListener("keydown", (e) => { if (e.key === "Enter") look(); });
    const line = el("div", "link-line"); line.append(inp, button("", t("linkOpen"), look));
    dialog(t("link"), el("p", "", t("linkSub")), pic, el("p", "center", t("linkScan")), ...(cut ? [el("p", "center", t("linkCut", cut))] : []), el("div", "pick-label", t("linkPaste")), line, bad, foot(button("", t("linkCopy"), () => copy(url)), button("primary", t("closeBtn"), close)));
  }
  function take(raw) {
    const d = C.check(raw, manifest), items = state.playlist.items, fresh = d.favs.map((i) => "builtin/" + i).filter((i) => !items.includes(i)), vals = Object.keys(d.values), sets = Object.keys(d.settings).length, list = el("ul", "link-list"), add = (x) => list.append(el("li", "", x));
    if (!fresh.length && !vals.length && !sets && !d.current) { G.toast(t("linkBad")); return; }
    if (d.current) add(t("linkCur", G.wName(byId("builtin/" + d.current)))); if (fresh.length) add(t("linkFavs", fresh.length)); if (vals.length) add(t("linkVals", vals.length)); if (sets) add(t("linkSets"));
    dialog(t("linkAsk"), list, foot(button("", t("edCancel"), close), button("primary", t("linkTake"), () => {
      if (fresh.length) { items.push(...fresh); send("playlist", { playlist: state.playlist }); }
      for (const i of vals) { const w = byId("builtin/" + i); state.values[w.id] = Object.assign(G.defaults(w), d.values[i]); send("values", { id: w.id, values: state.values[w.id] }); }
      const s = d.settings, put = (key, value) => { state.settings[key] = value; send("setting", { key, value }); };
      if (s.theme != null) put("colorTheme", Object.keys(THEMES).find((k) => THEMES[k] === s.theme.toLowerCase()) || s.theme); if (s.depth != null) put("depth", String(s.depth)); if (s.wx != null) put("weatherAll", s.wx); if (s.work) put("focusWork", s.work); if (s.rest) put("focusRest", s.rest);
      close(); if (d.current) G.apply("builtin/" + d.current); G.renderAll(true); G.toast(t("linkDone"));
    })));
  }

  $("focusBtn").addEventListener("click", focusDialog); $("btnFocusRow").addEventListener("click", focusDialog); $("btnLinkRow").addEventListener("click", linkDialog);
  window.AsciiTogether = { render: renderChip, phase, take };
})();
