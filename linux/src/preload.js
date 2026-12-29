// Brücke zwischen Seite und App. Die Seiten kennen nur window.chrome.webview, genau wie unter Windows; so laufen Galerie und Wallpaper
// unverändert. Befehle senden darf allein die Galerie (die App prüft das noch einmal).
"use strict";
const { contextBridge, ipcRenderer, webUtils } = require("electron");
const gallery = process.argv.includes("--asciilive-gallery");

contextBridge.executeInMainWorld({
  func: (host, isGallery) => {
    // WebRTC und WebTransport fallen nicht unter die Content-Security-Policy und könnten die Internetsperre umgehen
    for (const k of ["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel", "RTCIceTransport", "RTCDtlsTransport", "WebTransport"]) try { delete window[k]; Object.defineProperty(window, k, { value: undefined, writable: false, configurable: false }); } catch { /* gibt es nicht */ }
    const list = new Set();
    host.on((data) => { for (const f of [...list]) f({ data }); });
    const webview = { addEventListener: (type, f) => { if (type === "message") list.add(f); }, removeEventListener: (type, f) => list.delete(f) };
    if (isGallery) {
      webview.postMessage = (m) => host.post(JSON.stringify(m));
      webview.postMessageWithAdditionalObjects = (m, files) => host.files(JSON.stringify(m), [...files]);
    }
    Object.defineProperty(window, "chrome", { value: Object.assign(window.chrome || {}, { webview }), configurable: true });
  },
  args: [{
    on: (f) => { ipcRenderer.on("msg", (_, data) => f(data)); },
    post: gallery ? (json) => ipcRenderer.send("cmd", json, []) : () => {},
    files: gallery ? (json, files) => ipcRenderer.send("cmd", json, files.map((f) => webUtils.getPathForFile(f)).filter(Boolean)) : () => {},
  }, gallery],
});
