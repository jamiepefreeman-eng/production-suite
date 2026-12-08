// Injected into the in-app SongSelect window (ccli_window.rs). That window shows the real CCLI website
// and has no access to the app's commands, so a song file the page downloads is handed over by
// navigating to https://production-suite.invalid/import?name=…&text=… — the app cancels that
// navigation and imports the text. Covers the ways sites start downloads: <a download>, files the page
// builds itself (blob:/data: links), window.open, and a lyrics file the window would just display.
(function () {
  if (window.__psSongs) return;
  window.__psSongs = 1;
  var BRIDGE = "https://production-suite.invalid/import";
  var MAX = 300000;
  var blobs = {};
  var oc = URL.createObjectURL;
  URL.createObjectURL = function (o) {
    var u = oc.apply(URL, arguments);
    try {
      if (o instanceof Blob) blobs[u] = o;
    } catch (e) {}
    return u;
  };

  function isSongName(n) {
    return /\.(txt|cho|chordpro|chopro|crd|pro|xml|pro6)$/i.test(n || "");
  }
  function looksLikeLyrics(t) {
    var head = t.slice(0, 200).trim().toLowerCase();
    // Web pages and JSON aren't songs (ChordPro also starts with "{", but "{title:", not '{"').
    if (/^(<!doctype|<html|\{\s*"|\[\s*[{"\d\]])/.test(head)) return false;
    return /CCLI|\{\s*(title|t|ccli|soc|start_of_chorus)\s*[:}]|<song[\s>]/i.test(t) || t.split("\n").length >= 4;
  }
  function nameFrom(cd, url) {
    var m = /filename\*=UTF-8''([^;]+)/i.exec(cd || "") || /filename="?([^";]+)"?/i.exec(cd || "");
    if (m) {
      try {
        return decodeURIComponent(m[1]);
      } catch (e) {
        return m[1];
      }
    }
    try {
      var p = new URL(url, location.href).pathname.split("/").pop();
      if (p && /\.\w{2,8}$/.test(p)) return decodeURIComponent(p);
    } catch (e) {}
    return "";
  }
  function toast(msg) {
    try {
      var d = document.createElement("div");
      d.textContent = msg;
      d.style.cssText =
        "position:fixed;right:16px;bottom:16px;z-index:2147483647;background:#1f2937;color:#fff;padding:10px 14px;border-radius:8px;" +
        "font:14px -apple-system,Segoe UI,sans-serif;box-shadow:0 6px 24px rgba(0,0,0,.35);border-left:4px solid #f59e0b";
      document.body.appendChild(d);
      setTimeout(function () {
        d.remove();
      }, 4000);
    } catch (e) {}
  }
  function deliver(text, name) {
    toast("♫ Sent to Production Control — it's in your Library's Inbox");
    location.assign(BRIDGE + "?name=" + encodeURIComponent(name || "song.txt") + "&text=" + encodeURIComponent(text));
  }
  // Song text → the app. Anything else (a chord chart PDF…) is shown in this window instead.
  function handleBlob(blob, name, fallbackUrl) {
    var t = (blob.type || "").toLowerCase();
    var maybeText = blob.size <= MAX && !/pdf|image|audio|video|zip/.test(t) && !/\.pdf$/i.test(name || "");
    if (!maybeText) {
      if (fallbackUrl) location.assign(fallbackUrl);
      return;
    }
    blob.text().then(function (text) {
      if (isSongName(name) || looksLikeLyrics(text)) deliver(text, name || "song.txt");
      else if (fallbackUrl) location.assign(fallbackUrl);
    });
  }
  function fetchAndHandle(url, name) {
    fetch(url, { credentials: "include" })
      .then(function (r) {
        var n = name || nameFrom(r.headers.get("content-disposition"), url);
        return r.blob().then(function (b) {
          handleBlob(b, n, url);
        });
      })
      .catch(function () {
        location.assign(url);
      });
  }
  function isDownloadLink(a) {
    var h = a.getAttribute("href") || "";
    return a.hasAttribute("download") || /^(blob|data):/i.test(h);
  }
  function takeAnchor(a) {
    var href = a.href;
    var name = a.getAttribute("download") || "";
    var b = blobs[href];
    if (b) handleBlob(b, name, href);
    else fetchAndHandle(href, name);
  }

  document.addEventListener(
    "click",
    function (ev) {
      var a = ev.target && ev.target.closest ? ev.target.closest("a[href]") : null;
      if (a && isDownloadLink(a)) {
        ev.preventDefault();
        ev.stopPropagation();
        takeAnchor(a);
      }
    },
    true,
  );
  var anchorClick = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () {
    if (this.getAttribute("href") && isDownloadLink(this)) return takeAnchor(this);
    return anchorClick.apply(this, arguments);
  };
  var open = window.open;
  window.open = function (u) {
    var s = u == null ? "" : String(u);
    if (/^blob:/i.test(s)) {
      var b = blobs[s];
      if (b) handleBlob(b, "", s);
      else fetchAndHandle(s, "");
      return null;
    }
    if (/download|lyric|chordpro|\.(txt|cho|pdf)(\?|$)/i.test(s)) {
      fetchAndHandle(s, "");
      return null;
    }
    return open.apply(window, arguments);
  };

  // A lyrics file shown as plain text in this window: send it and go back.
  function onLoad() {
    try {
      var ct = (document.contentType || "").toLowerCase();
      if (ct.indexOf("text/plain") === 0 && document.body) {
        var t = document.body.innerText || "";
        if (/CCLI Song #|\{\s*(title|ccli)\s*:/i.test(t)) {
          var n = nameFrom("", location.href) || "song.txt";
          if (!/\.\w{2,8}$/.test(n)) n += ".txt";
          deliver(t, n);
          setTimeout(function () {
            history.back();
          }, 400);
          return;
        }
      }
      // A small Back button: this window has no browser toolbar.
      if (history.length > 1 && !document.getElementById("__ps_back")) {
        var bk = document.createElement("button");
        bk.id = "__ps_back";
        bk.textContent = "◀ Back";
        bk.title = "Back (Production Control)";
        bk.style.cssText =
          "position:fixed;left:12px;bottom:12px;z-index:2147483646;padding:6px 10px;border-radius:6px;border:1px solid #9ca3af;" +
          "background:rgba(255,255,255,.92);color:#111;font:13px -apple-system,Segoe UI,sans-serif;cursor:pointer;opacity:.85";
        bk.onclick = function () {
          history.back();
        };
        document.body.appendChild(bk);
      }
    } catch (e) {}
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", onLoad);
  else onLoad();
})();
