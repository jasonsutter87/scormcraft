/* SCORMCraft review layer.
 *
 * Added to a review copy of a course. A reviewer types their name once, picks
 * a slide (and, if they like, a spot on it) and writes a comment. Comments are
 * kept in this browser's localStorage, keyed by course and revision, and leave
 * only when the reviewer presses "Export comments", which downloads a small
 * JSON file. Nothing is sent anywhere: this script makes no network requests
 * and loads nothing from outside the folder.
 */
(function () {
  "use strict";
  var cfg = window.__scormcraftReview;
  if (!cfg || window.__scormcraftReviewStarted) return;
  window.__scormcraftReviewStarted = true;

  var MAX_TEXT = 5000, MAX_NAME = 255;
  var storeKey = "scormcraft-review:v1:" + cfg.courseId + ":" + cfg.revision;
  var nameKey = "scormcraft-review:name";
  var memory = { name: "", comments: [] };
  var storageOk = true;

  function read(key) { try { return window.localStorage.getItem(key); } catch (e) { storageOk = false; return null; } }
  function write(key, value) { try { window.localStorage.setItem(key, value); } catch (e) { storageOk = false; } }

  var name = (read(nameKey) || memory.name || "").slice(0, MAX_NAME);
  var comments = [];
  try {
    var saved = JSON.parse(read(storeKey) || "[]");
    if (Array.isArray(saved)) comments = saved.filter(function (c) { return c && typeof c.text === "string"; });
  } catch (e) { comments = []; }

  function save() { write(storeKey, JSON.stringify(comments)); }
  function newId() {
    var b = new Uint8Array(8);
    if (window.crypto && window.crypto.getRandomValues) window.crypto.getRandomValues(b);
    else for (var i = 0; i < 8; i++) b[i] = Math.floor(Math.random() * 256);
    return Array.prototype.map.call(b, function (x) { return ("0" + x.toString(16)).slice(-2); }).join("");
  }
  function slideName(id) {
    for (var i = 0; i < cfg.slides.length; i++) if (cfg.slides[i].id === id) return cfg.slides[i].name;
    return "";
  }

  var host = document.createElement("div");
  host.id = "scormcraft-review-root";
  host.style.cssText = "position:fixed;inset:0;pointer-events:none;z-index:2147483000;";
  var root = host.attachShadow({ mode: "open" });
  root.innerHTML =
    '<style>' +
    ':host{all:initial}*{box-sizing:border-box;font-family:system-ui,-apple-system,"Segoe UI",sans-serif}' +
    '.fab,.panel,.pin,.catch{pointer-events:auto}' +
    '.fab{position:fixed;right:16px;bottom:16px;background:#1f6b5c;color:#fff;border:0;border-radius:999px;padding:10px 16px;font-size:14px;cursor:pointer;box-shadow:0 2px 8px rgba(0,0,0,.3)}' +
    '.fab:focus-visible,button:focus-visible,textarea:focus-visible,input:focus-visible{outline:3px solid #f2c230;outline-offset:2px}' +
    '.panel{position:fixed;right:16px;bottom:16px;width:min(340px,calc(100vw - 32px));max-height:calc(100vh - 32px);overflow:auto;background:#fffdf7;color:#15131c;border:1px solid #c9c4b4;border-radius:10px;padding:12px;box-shadow:0 6px 24px rgba(0,0,0,.3);font-size:14px}' +
    '.panel[hidden],.fab[hidden],.catch[hidden]{display:none}' +
    'h2{font-size:15px;margin:0 0 6px;display:flex;align-items:center;justify-content:space-between}' +
    'p{margin:6px 0;line-height:1.35}.muted{color:#5b5868;font-size:12.5px}' +
    'label{display:block;font-size:12.5px;margin:8px 0 3px}' +
    'input,textarea{width:100%;font-size:14px;padding:6px 8px;border:1px solid #9a9686;border-radius:6px;background:#fff;color:#15131c}' +
    'textarea{min-height:76px;resize:vertical}' +
    'button{font-size:13px;padding:6px 10px;border-radius:6px;border:1px solid #1f6b5c;background:#fff;color:#14493f;cursor:pointer}' +
    'button.primary{background:#1f6b5c;color:#fff}button:disabled{opacity:.5;cursor:default}' +
    '.row{display:flex;gap:8px;margin-top:8px;flex-wrap:wrap}' +
    'ul{list-style:none;margin:8px 0 0;padding:0}li{border-top:1px solid #e1ddcf;padding:6px 0}' +
    'li .t{white-space:pre-wrap;overflow-wrap:anywhere}li .m{display:flex;justify-content:space-between;gap:8px;font-size:12px;color:#5b5868}' +
    'li button{font-size:12px;padding:2px 6px}' +
    '.pin{position:fixed;width:24px;height:24px;margin:-24px 0 0 -12px;border-radius:50% 50% 50% 0;transform:rotate(-45deg);background:#c0392b;color:#fff;border:2px solid #fff;display:flex;align-items:center;justify-content:center;font-size:12px;padding:0}' +
    '.pin span{transform:rotate(45deg)}' +
    '.catch{position:fixed;inset:0;cursor:crosshair;background:rgba(31,107,92,.12)}' +
    '.hint{position:fixed;left:50%;top:12px;transform:translateX(-50%);background:#15131c;color:#fff;padding:6px 12px;border-radius:6px;font-size:13px}' +
    '.err{color:#a1261b;font-size:12.5px}' +
    '@media (prefers-color-scheme:dark){.panel{background:#23212c;color:#f1eee3;border-color:#4a4658}input,textarea{background:#15131c;color:#f1eee3;border-color:#6a6678}button{background:#23212c;color:#9fd8c6;border-color:#9fd8c6}button.primary{background:#9fd8c6;color:#15131c}.muted,li .m{color:#b5b1c0}li{border-color:#3a3748}}' +
    '</style>' +
    '<button class="fab" type="button" aria-label="Leave a comment">Leave a comment</button>' +
    '<section class="panel" role="dialog" aria-label="Review comments" hidden>' +
    '<h2><span>Review</span><button type="button" class="close" aria-label="Close">Close</button></h2>' +
    '<div class="who"></div>' +
    '<form class="compose" hidden>' +
    '<p class="muted slide"></p>' +
    '<label for="sc-text">Your comment</label>' +
    '<textarea id="sc-text" maxlength="' + MAX_TEXT + '"></textarea>' +
    '<div class="row"><button type="button" class="pinbtn"></button>' +
    '<button type="submit" class="primary">Add comment</button></div>' +
    '<p class="err" role="alert"></p>' +
    '</form>' +
    '<ul class="list" aria-label="Comments left on this slide"></ul>' +
    '<div class="row"><button type="button" class="export">Export comments</button></div>' +
    '<p class="muted foot"></p>' +
    '</section>' +
    '<div class="pins"></div>' +
    '<div class="catch" hidden></div>';
  function $(sel) { return root.querySelector(sel); }
  var fab = $(".fab"), panel = $(".panel"), whoBox = $(".who"), form = $(".compose");
  var textArea = $("#sc-text"), pinBtn = $(".pinbtn"), list = $(".list"), errBox = $(".err");
  var slideLine = $(".slide"), exportBtn = $(".export"), foot = $(".foot"), pinsBox = $(".pins"), catcher = $(".catch");

  var pending = null; // { x, y } or null
  var picking = false;

  function viewport() { return document.querySelector(".scormcraft-viewport"); }
  function currentSlide() { var v = viewport(); return v ? v.getAttribute("data-slide-id") : null; }
  function stageRect() {
    var v = viewport();
    var s = v && v.querySelector(".scormcraft-scaler");
    if (!s || v.classList.contains("reflow")) return null;
    var r = s.getBoundingClientRect();
    return r.width > 0 && r.height > 0 ? r : null;
  }

  function renderWho() {
    whoBox.textContent = "";
    if (!name) {
      var l = document.createElement("label"); l.textContent = "Your name"; l.htmlFor = "sc-name";
      var i = document.createElement("input"); i.id = "sc-name"; i.maxLength = MAX_NAME; i.autocomplete = "name";
      var b = document.createElement("button"); b.type = "button"; b.className = "primary"; b.textContent = "Continue";
      var row = document.createElement("div"); row.className = "row"; row.appendChild(b);
      var p = document.createElement("p"); p.className = "muted"; p.textContent = "Type your name once. It goes in the comments file you send back.";
      function go() { var v = i.value.trim(); if (!v) { i.focus(); return; } name = v.slice(0, MAX_NAME); write(nameKey, name); memory.name = name; renderAll(); textArea.focus(); }
      b.addEventListener("click", go);
      i.addEventListener("keydown", function (e) { if (e.key === "Enter") { e.preventDefault(); go(); } });
      whoBox.appendChild(p); whoBox.appendChild(l); whoBox.appendChild(i); whoBox.appendChild(row);
      form.hidden = true;
    } else {
      var p2 = document.createElement("p"); p2.className = "muted";
      p2.appendChild(document.createTextNode("Commenting as "));
      var s = document.createElement("strong"); s.textContent = name; p2.appendChild(s);
      p2.appendChild(document.createTextNode(" "));
      var ch = document.createElement("button"); ch.type = "button"; ch.textContent = "Change"; ch.style.fontSize = "12px";
      ch.addEventListener("click", function () { name = ""; renderAll(); });
      p2.appendChild(ch);
      whoBox.appendChild(p2);
      form.hidden = false;
    }
  }

  function renderList() {
    var slide = currentSlide();
    var nm = slide ? slideName(slide) : "";
    slideLine.textContent = slide ? "On the slide: " + (nm || "this slide") : "Open a slide to comment on it, or comment on the whole course.";
    list.textContent = "";
    var shown = 0;
    comments.forEach(function (c, idx) {
      if ((c.slideId || null) !== (slide || null)) return;
      shown++;
      var li = document.createElement("li");
      var m = document.createElement("div"); m.className = "m";
      var when = document.createElement("span");
      when.textContent = (c.x != null ? "Pinned " : "") + new Date(c.createdAt).toLocaleString();
      var del = document.createElement("button"); del.type = "button"; del.textContent = "Delete";
      del.setAttribute("aria-label", "Delete this comment");
      del.addEventListener("click", function () { comments.splice(comments.indexOf(c), 1); save(); renderAll(); });
      m.appendChild(when); m.appendChild(del);
      var t = document.createElement("div"); t.className = "t"; t.textContent = c.text;
      li.appendChild(m); li.appendChild(t); list.appendChild(li);
    });
    var total = comments.length;
    exportBtn.disabled = total === 0 || !name;
    exportBtn.textContent = "Export comments (" + total + ")";
    foot.textContent = storageOk
      ? "Comments stay in this browser until you export them. Send the file to whoever asked for the review."
      : "This browser won't keep comments between visits, so export them before you close the page.";
    var rect = stageRect();
    pinBtn.textContent = pending ? "Pinned. Choose again" : "Pin to a spot";
    pinBtn.disabled = !rect || !slide;
    pinBtn.title = rect ? "" : "Pins need the full slide on screen";
  }

  function renderPins() {
    pinsBox.textContent = "";
    var rect = stageRect(), slide = currentSlide();
    if (!rect || !slide || panel.hidden) return;
    var n = 0;
    comments.forEach(function (c) {
      if (c.slideId !== slide || c.x == null || c.y == null) return;
      n++;
      var p = document.createElement("div"); p.className = "pin";
      p.style.left = rect.left + c.x * rect.width + "px"; p.style.top = rect.top + c.y * rect.height + "px";
      p.title = c.text.slice(0, 80);
      var s = document.createElement("span"); s.textContent = String(n); p.appendChild(s);
      pinsBox.appendChild(p);
    });
    if (pending) {
      var q = document.createElement("div"); q.className = "pin"; q.style.background = "#1f6b5c";
      q.style.left = rect.left + pending.x * rect.width + "px"; q.style.top = rect.top + pending.y * rect.height + "px";
      pinsBox.appendChild(q);
    }
  }

  function renderAll() { renderWho(); renderList(); renderPins(); }

  function open() { panel.hidden = false; fab.hidden = true; renderAll(); (name ? textArea : root.querySelector("#sc-name")).focus(); }
  function close() { panel.hidden = true; fab.hidden = false; picking = false; catcher.hidden = true; renderPins(); fab.focus(); }
  fab.addEventListener("click", open);
  $(".close").addEventListener("click", close);

  pinBtn.addEventListener("click", function () {
    if (!stageRect()) return;
    picking = true; catcher.hidden = false; catcher.textContent = "";
    var h = document.createElement("div"); h.className = "hint"; h.textContent = "Click the spot on the slide (Esc to cancel)";
    catcher.appendChild(h);
  });
  catcher.addEventListener("click", function (e) {
    var rect = stageRect();
    picking = false; catcher.hidden = true;
    if (!rect) return;
    var x = (e.clientX - rect.left) / rect.width, y = (e.clientY - rect.top) / rect.height;
    if (x < 0 || x > 1 || y < 0 || y > 1) { errBox.textContent = "That spot is outside the slide."; return; }
    errBox.textContent = "";
    pending = { x: Math.round(x * 10000) / 10000, y: Math.round(y * 10000) / 10000 };
    renderAll(); textArea.focus();
  });
  document.addEventListener("keydown", function (e) {
    if (e.key === "Escape" && picking) { picking = false; catcher.hidden = true; }
  });

  form.addEventListener("submit", function (e) {
    e.preventDefault();
    var text = textArea.value.trim();
    if (!name) { errBox.textContent = "Type your name first."; return; }
    if (!text) { errBox.textContent = "Write a comment first."; return; }
    var slide = currentSlide();
    comments.push({
      id: newId(), slideId: slide || null,
      x: pending ? pending.x : null, y: pending ? pending.y : null,
      text: text.slice(0, MAX_TEXT), createdAt: new Date().toISOString()
    });
    save(); textArea.value = ""; pending = null; errBox.textContent = ""; renderAll();
  });

  function slug(s) { return s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40) || "reviewer"; }
  exportBtn.addEventListener("click", function () {
    if (!comments.length || !name) return;
    var doc = {
      format: "scormcraft-review", version: 1,
      course: { id: cfg.courseId, revision: cfg.revision, title: cfg.title },
      reviewer: { name: name },
      exportedAt: new Date().toISOString(),
      comments: comments.map(function (c) {
        return { id: c.id, slideId: c.slideId || null, x: c.x == null ? null : c.x, y: c.y == null ? null : c.y, text: c.text, createdAt: c.createdAt };
      })
    };
    var blob = new Blob([JSON.stringify(doc, null, 2)], { type: "application/json" });
    var a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = "scormcraft-review-" + slug(name) + ".json";
    root.appendChild(a); a.click(); a.remove();
    setTimeout(function () { URL.revokeObjectURL(a.href); }, 5000);
  });

  var last = "";
  setInterval(function () {
    var key = currentSlide() + "|" + (stageRect() ? JSON.stringify(stageRect()) : "") + "|" + panel.hidden;
    if (key !== last) { last = key; if (!panel.hidden) { renderList(); renderPins(); } }
  }, 300);
  window.addEventListener("resize", renderPins);

  function mount() { if (!host.isConnected) document.body.appendChild(host); }
  if (document.body) mount(); else document.addEventListener("DOMContentLoaded", mount);
})();
