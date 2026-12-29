/* AsciiLive – Bewegung in der Windows-Galerie: kurz, ruhig und mit denselben Kurven wie in der Android-App.
 * Schaltet jemand in Windows „Animationseffekte“ aus, bewegt sich nichts.
 */
(function () {
  "use strict";
  const EASE = "cubic-bezier(.2, 0, 0, 1)", SOFT = "cubic-bezier(.05, .7, .1, 1)", OUT = "cubic-bezier(.3, 0, .8, .15)";
  const calm = matchMedia("(prefers-reduced-motion: reduce)"), $ = (id) => document.getElementById(id);
  function move(e, frames, ms, ease = EASE, delay = 0) {
    if (calm.matches || !e || document.hidden) return Promise.resolve();
    return new Promise((ok) => { const a = e.animate(frames, { duration: ms, easing: ease, delay, fill: "both" }); a.onfinish = () => { a.cancel(); ok(); }; a.oncancel = () => ok(); });
  }
  /** zählt mit, damit ein altes Schließen kein neues Öffnen überschreibt */
  const turn = (e) => (e._turn = (e._turn || 0) + 1);
  const pop = (e) => move(e, [{ transform: "scale(.96)" }, { transform: "none" }], 320, SOFT);

  /** Sichtbare Kinder kommen kurz nacheinander herein */
  function arrive(box, x, y, delay = 0, step = 16) {
    const end = box.closest(".scroll") ? box.closest(".scroll").getBoundingClientRect().bottom : innerHeight; let k = 0;
    for (const e of box.children) { const r = e.getBoundingClientRect(); if (r.top > end) break; if (r.height) move(e, [{ opacity: 0, transform: `translate(${x}px, ${y}px)` }, { opacity: 1, transform: "none" }], 380, SOFT, delay + Math.min(k++, 22) * step); }
  }
  /** Lage der sichtbaren Kacheln merken; danach rutschen sie an den neuen Platz, neue erscheinen */
  function remember(grid) { const m = new Map(); if (!calm.matches) for (const e of grid.children) { const r = e.getBoundingClientRect(); if (e.dataset.id && r.bottom > 0 && r.top < innerHeight) m.set(e.dataset.id, r); } return m; }
  function glide(grid, old) {
    if (calm.matches) return;
    for (const e of grid.children) { const r = e.getBoundingClientRect(), o = old.get(e.dataset.id); if (r.top > innerHeight) break; if (!o) move(e, [{ opacity: 0, transform: "scale(.95)" }, { opacity: 1, transform: "none" }], 240, SOFT); else if (o.left !== r.left || o.top !== r.top) move(e, [{ transform: `translate(${o.left - r.left}px, ${o.top - r.top}px)` }, { transform: "none" }], 320); }
  }
  /** Seitenwechsel: tiefer hinein kommt die neue Seite von rechts, zurück von links; Abschnitte folgen nacheinander */
  function page(view, dir) {
    move(view, [{ opacity: 0, transform: `translateX(${46 * dir}px)` }, { opacity: 1, transform: "none" }], 380, SOFT);
    const s = view.querySelector(".settings"); if (s) [...s.children].slice(0, 5).forEach((c, i) => move(c, [{ opacity: 0, transform: `translateX(${22 * dir}px)` }, { opacity: 1, transform: "none" }], 380, SOFT, 40 + i * 30));
  }
  /** Das Bild der Kachel fliegt in die große Vorschau und bleibt dort stehen, bis das Wallpaper läuft */
  function hero(img, box, frame) {
    box.querySelectorAll(".hero").forEach((e) => e.remove()); if (calm.matches || !img || !img.getAttribute("src") || !img.naturalWidth) return;
    const a = img.getBoundingClientRect(), b = box.getBoundingClientRect(); if (!a.width || !b.width || a.bottom < 0 || a.top > innerHeight) return;
    const cover = document.createElement("img"); cover.className = "hero"; cover.alt = ""; cover.src = img.src; box.append(cover);
    const fly = cover.cloneNode(); fly.className = "fly"; Object.assign(fly.style, { left: b.left + "px", top: b.top + "px", width: b.width + "px", height: b.height + "px" }); document.body.append(fly); cover.style.visibility = "hidden";
    let loaded = false, landed = false; const leave = () => { if (loaded && landed) move(cover, [{ opacity: 1 }, { opacity: 0 }], 260, "linear", 220).then(() => cover.remove()); };
    frame.addEventListener("load", () => { loaded = true; leave(); }, { once: true }); setTimeout(() => { loaded = true; leave(); }, 2600);
    move(fly, [{ transform: `translate(${a.left - b.left}px, ${a.top - b.top}px) scale(${a.width / b.width}, ${a.height / b.height})`, borderRadius: "14px" }, { transform: "none", borderRadius: "10px" }], 400).then(() => { cover.style.visibility = ""; fly.remove(); landed = true; leave(); });
  }
  /** Gruppen in den Reglern auf- und zuklappen */
  document.addEventListener("click", (e) => {
    const sum = e.target.closest && e.target.closest("details > summary"); if (!sum || calm.matches) return; const d = sum.parentElement; e.preventDefault();
    const n = turn(d), h0 = d.offsetHeight, open = !d.open || d.classList.contains("folding"); d.classList.toggle("folding", !open); d.open = true; d.style.overflow = "hidden"; const h1 = open ? d.scrollHeight : sum.offsetHeight + parseFloat(getComputedStyle(d).paddingTop) + 1;
    move(d, [{ height: h0 + "px" }, { height: h1 + "px" }], open ? 280 : 220).then(() => { if (d._turn !== n) return; d.style.overflow = ""; if (!open) d.open = false; d.classList.remove("folding"); });
  });
  /** Dialoge, Menü und Hinweise: Die übrigen Skripte setzen nur hidden, hier werden daraus weiche Übergänge */
  const SHOW = { modal: [[{ opacity: 0 }, { opacity: 1 }], 200], menu: [[{ opacity: 0, transform: "translateY(-6px) scale(.98)" }, { opacity: 1, transform: "none" }], 180], toast: [[{ opacity: 0, transform: "translate(-50%, 14px) scale(.96)" }, { opacity: 1, transform: "translate(-50%, 0)" }], 300], plain: [[{ opacity: 0 }, { opacity: 1 }], 200] };
  function watch(e, kind) {
    if (!e) return; let was = e.hidden;
    new MutationObserver(() => {
      if (e.hidden === was) return; was = e.hidden; const [frames, ms] = SHOW[kind], n = turn(e), card = kind === "modal" && e.querySelector(".modal-card");
      if (!e.hidden) { e.classList.remove("leaving"); move(e, frames, ms, SOFT); if (card) move(card, [{ transform: "translateY(18px) scale(.97)" }, { transform: "none" }], 340, SOFT); return; }
      if (calm.matches) return; e.classList.add("leaving"); if (card) move(card, [{ transform: "none" }, { transform: "translateY(10px) scale(.98)" }], 150, OUT);
      move(e, frames.slice().reverse(), 150, OUT).then(() => { if (e._turn === n) e.classList.remove("leaving"); });
    }).observe(e, { attributes: true, attributeFilter: ["hidden"] });
  }
  document.addEventListener("DOMContentLoaded", () => { document.querySelectorAll(".modal").forEach((e) => watch(e, "modal")); watch($("ctPop"), "menu"); watch($("toast"), "toast"); for (const id of ["importBox", "dropHint"]) watch($(id), "plain"); });
  /** Start: erst die Seitenleiste, dann die Kacheln */
  function enter() {
    document.documentElement.classList.remove("wait"); [...document.querySelectorAll(".sidebar .brand, .nav li, .sidebar-foot > *")].slice(0, 26).forEach((e, i) => { if (!e.classList.contains("nav-indicator")) move(e, [{ opacity: 0, transform: "translateX(-14px)" }, { opacity: 1, transform: "none" }], 420, SOFT, i * 16); });
    move(document.querySelector("#libraryView .toolbar"), [{ opacity: 0, transform: "translateY(-8px)" }, { opacity: 1, transform: "none" }], 420, SOFT, 60); arrive($("grid"), 0, 30, 100, 22); move($("detail"), [{ opacity: 0, transform: "translateX(30px)" }, { opacity: 1, transform: "none" }], 460, SOFT, 120);
  }
  window.AsciiMotion = { move, arrive, remember, glide, page, hero, pop, enter, turn, EASE, SOFT, OUT, get calm() { return calm.matches; } };
})();
