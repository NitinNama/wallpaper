/* Brücke vom QR-Code in die App. Liest nur den Teil hinter dem # und schickt nichts weg. */
(function () {
  "use strict";
  const T = {
    en: ["Take over your favorites and settings", "Open ascii live to see what is in this code. Nothing changes until you confirm.", "On your PC, open AsciiLive → Settings → Connect phone and PC and paste this link there.", "This link is incomplete. Please scan the code again.", "Open in ascii live", "Copy link", "Copied", "Get the app", "Everything is in the link itself, behind the #. This part is never sent to a server. Needs ascii live 1.9 or later."],
    de: ["Favoriten und Einstellungen übernehmen", "Öffne ascii live, um zu sehen, was in diesem Code steckt. Es ändert sich nichts, bevor du zustimmst.", "Öffne am PC AsciiLive → Einstellungen → Handy und PC verbinden und füge diesen Link dort ein.", "Dieser Link ist unvollständig. Bitte scanne den Code noch einmal.", "In ascii live öffnen", "Link kopieren", "Kopiert", "App holen", "Alles steckt im Link selbst, hinter dem #. Dieser Teil wird nie an einen Server geschickt. Braucht ascii live 1.9 oder neuer."],
  }, L = T[(navigator.language || "en").slice(0, 2)] || T.en, $ = (id) => document.getElementById(id), code = location.hash.slice(1), ok = /^[01][\w-]{8,20000}$/.test(code), android = /Android/i.test(navigator.userAgent);
  if (L === T.de) document.documentElement.lang = "de";
  $("title").textContent = L[0]; $("text").textContent = ok ? (android ? L[1] : L[2]) : L[3]; $("get").textContent = L[7]; $("fine").textContent = L[8];
  if (!ok) return;
  if (android) { $("open").hidden = false; $("open").textContent = L[4]; $("open").href = "intent://connect?d=" + code + "#Intent;scheme=asciilive;package=io.github.samet04.asciilive;end"; }
  $("copy").hidden = false; $("copy").textContent = L[5];
  $("copy").addEventListener("click", async () => { try { await navigator.clipboard.writeText(location.href); $("copy").textContent = L[6]; } catch (e) { /* gesperrt: Der Link steht in der Adresszeile */ } });
})();
