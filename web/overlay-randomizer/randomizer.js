/* Killer randomizer overlay client. ES5 on purpose (OBS browser = older Chromium).
 * Query parameters:
 *   ?debug=1     show connection status (never use in the OBS source)
 *   ?token=…     access token if the app requires one
 *   ?scale=1.5   scale the overlay (overrides the scale from the app settings)
 *
 * State message: {"type":"state","data":{ …streak fields…, "randomizer":{ accent, scale,
 *   tile_opacity, reel:[{slug, name}, …], start, target, started_unix_ms, spin_ms }}}
 *   (RandomizerOverlayView in crates/core)
 *
 * The app sends the whole reel once per spin; the page moves it from card `start` to card `target`.
 * The app and the browser run on the same computer, so both read the same clock.
 */
(function () {
  'use strict';

  var PITCH = 132;       // card width + gap
  var SIDE = 2;          // cards left and right of the middle one
  var SETTLE_MS = 300;   // the other cards dim once the reel has stopped
  var DIMMED = 0.4;

  function parseQuery(search) {
    var out = {};
    var s = (search || '').replace(/^\?/, '');
    if (!s) { return out; }
    var parts = s.split('&');
    for (var i = 0; i < parts.length; i++) {
      var kv = parts[i].split('=');
      out[decodeURIComponent(kv[0])] = kv.length > 1 ? decodeURIComponent(kv.slice(1).join('=')) : '';
    }
    return out;
  }

  var params = parseQuery(window.location.search);
  var debug = params.debug === '1';
  var root = document.getElementById('streak');
  var reelEl = document.getElementById('reel');
  var debugEl = document.getElementById('debug');
  var urlScale = parseFloat(params.scale);

  function isHexColor(s) {
    return typeof s === 'string' && /^#[0-9a-fA-F]{6}$/.test(s);
  }

  function isSlug(s) {
    return typeof s === 'string' && /^[a-z][a-z-]*$/.test(s);
  }

  // ---- appearance -----------------------------------------------------------
  function applyScale(scale) {
    if (!(scale > 0.1 && scale <= 10)) { scale = 1; }
    var v = scale === 1 ? '' : 'scale(' + scale + ')';
    root.style.webkitTransform = v;
    root.style.transform = v;
  }

  function applyAppearance(d) {
    if (isHexColor(d.accent)) {
      root.style.setProperty('--color-accent', d.accent);
    }
    var op = Number(d.tile_opacity);
    if (d.tile_opacity !== undefined && op >= 0 && op <= 1) {
      root.style.setProperty('--card-alpha', String(op));
    }
    applyScale(urlScale > 0 ? urlScale : Number(d.scale));
  }

  // ---- the reel -------------------------------------------------------------
  var cards = [];
  var current = null;
  var shownKey = null;
  var raf = 0;

  function buildReel(d) {
    reelEl.innerHTML = '';
    cards = [];
    for (var i = 0; i < d.reel.length; i++) {
      var card = document.createElement('div');
      card.className = 'killer-card';
      card.style.left = (i * PITCH) + 'px';
      var img = document.createElement('img');
      img.alt = '';
      if (isSlug(d.reel[i].slug)) { img.src = '/assets/killers/' + d.reel[i].slug + '.webp'; }
      var name = document.createElement('div');
      name.className = 'name';
      name.textContent = String(d.reel[i].name); // textContent: never interpreted as HTML
      card.appendChild(img);
      card.appendChild(name);
      reelEl.appendChild(card);
      cards.push(card);
    }
  }

  function frame() {
    raf = 0;
    var d = current;
    if (!d) { return; }
    var spun = typeof d.started_unix_ms === 'number';
    var elapsed = spun ? Math.max(0, Date.now() - d.started_unix_ms) : 0;
    var t = spun ? Math.min(1, elapsed / d.spin_ms) : 1;
    // same curve as RandomizerModel::position
    var pos = d.start + (d.target - d.start) * (1 - Math.pow(1 - t, 3));
    var settled = spun ? Math.max(0, Math.min(1, (elapsed - d.spin_ms) / SETTLE_MS)) : 0;
    var v = 'translate3d(' + ((SIDE - pos) * PITCH).toFixed(2) + 'px, 0, 0)';
    reelEl.style.webkitTransform = v;
    reelEl.style.transform = v;
    for (var i = 0; i < cards.length; i++) {
      var winner = spun && t >= 1 && i === d.target;
      cards[i].className = winner ? 'killer-card is-winner' : 'killer-card';
      // cards fade in and out at the edges
      var edge = Math.max(0, Math.min(1, (SIDE + 0.8 - Math.abs(i - pos)) / 0.8));
      cards[i].style.opacity = String(edge * (winner ? 1 : 1 - (1 - DIMMED) * settled));
    }
    if (spun && settled < 1) {
      raf = window.requestAnimationFrame(frame);
    }
  }

  var hasState = false;
  function applyState(all) {
    var d = all && all.randomizer;
    if (!d || !d.reel || !d.reel.length) { return; }
    applyAppearance(d);
    var key = JSON.stringify([d.started_unix_ms, d.reel]);
    if (key !== shownKey) {
      shownKey = key;
      buildReel(d);
    }
    current = d;
    if (raf) { window.cancelAnimationFrame(raf); }
    frame();
    if (!hasState) {
      hasState = true;
      root.className = root.className.replace(/\s*\bis-loading\b/g, '');
    }
  }

  // ---- debug status -------------------------------------------------------
  function status(online, text) {
    if (!debug) { return; }
    debugEl.hidden = false;
    debugEl.className = 'debug' + (online ? ' online' : '');
    debugEl.innerHTML = '';
    var dot = document.createElement('span');
    dot.className = 'dot';
    debugEl.appendChild(dot);
    debugEl.appendChild(document.createTextNode(text));
    if (online) {
      root.className = root.className.replace(/\s*\bdebug-offline\b/g, '');
    } else if (root.className.indexOf('debug-offline') < 0) {
      root.className += ' debug-offline';
    }
  }

  // ---- WebSocket with reconnect (exponential backoff) -----------------------
  var MIN_DELAY = 500;
  var MAX_DELAY = 10000;
  var delay = MIN_DELAY;
  var ws = null;

  function wsUrl() {
    var url = 'ws://' + window.location.host + '/ws';
    if (params.token) { url += '?token=' + encodeURIComponent(params.token); }
    return url;
  }

  function scheduleReconnect() {
    var wait = delay;
    delay = Math.min(MAX_DELAY, delay * 2);
    status(false, 'offline – retry in ' + (wait / 1000).toFixed(1) + 's');
    window.setTimeout(connect, wait);
  }

  function connect() {
    status(false, 'connecting…');
    try {
      ws = new WebSocket(wsUrl());
    } catch (e) {
      scheduleReconnect();
      return;
    }
    ws.onopen = function () {
      delay = MIN_DELAY;
      status(true, 'online');
    };
    ws.onmessage = function (ev) {
      var msg;
      try { msg = JSON.parse(ev.data); } catch (e) { return; }
      if (msg && msg.type === 'state') {
        applyState(msg.data);
        status(true, 'online · ' + new Date().toLocaleTimeString());
      }
    };
    ws.onclose = function () {
      ws = null;
      scheduleReconnect();
    };
    ws.onerror = function () {
      // onclose follows and schedules the reconnect
    };
  }

  connect();
})();
