/* 1v1 timer overlay client. ES5 on purpose (OBS browser = older Chromium).
 * Query parameters:
 *   ?debug=1     show connection status (never use in the OBS source)
 *   ?token=…     access token if the app requires one
 *   ?scale=1.5   scale the overlay (overrides the scale from the app settings)
 *
 * State message: {"type":"state","data":{ …streak fields…, "killer":{…}, "duel":{
 *   title, accent, scale, tile_opacity, tiles:{role,time,wins},
 *   players:[{name, role, time_ms, wins, winner}, …], phase, base_ms, started_unix_ms,
 *   status, complete, winner }}}  (DuelOverlayView in crates/core)
 *
 * The timer is not pushed as a ticking number: while phase is "running" the page shows
 * base_ms + (now - started_unix_ms), otherwise base_ms. The app and the browser run on the
 * same computer, so both read the same clock.
 */
(function () {
  'use strict';

  var MAX_MS = 5999990; // 99:59.99, same cap as the app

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
  var debugEl = document.getElementById('debug');
  var titleEl = document.getElementById('title');
  var statusEl = document.getElementById('status-text');
  var timerEl = document.getElementById('timer');
  var urlScale = parseFloat(params.scale);

  function isHexColor(s) {
    return typeof s === 'string' && /^#[0-9a-fA-F]{6}$/.test(s);
  }

  function setClass(el, name, on) {
    var has = (' ' + el.className + ' ').indexOf(' ' + name + ' ') >= 0;
    if (on && !has) {
      el.className += ' ' + name;
    } else if (!on && has) {
      el.className = el.className.replace(new RegExp('\\s*\\b' + name + '\\b', 'g'), '');
    }
  }

  // ---- the player panels ----------------------------------------------------
  function panel(id) {
    var el = document.getElementById(id);
    return {
      el: el,
      name: el.querySelector('[data-f="name"]'),
      wins: el.querySelector('[data-f="wins"]'),
      winsBox: el.querySelector('[data-badge="wins"]'),
      role: el.querySelector('[data-f="role"]'),
      roleBox: el.querySelector('[data-badge="role"]'),
      time: el.querySelector('[data-f="time"]'),
      timeBox: el.querySelector('[data-badge="time"]')
    };
  }
  var panels = [panel('player0'), panel('player1')];

  // ---- the timer: one fixed-width cell per character ------------------------
  var cells = [];
  var layout = 'dd:dd.dd';
  for (var c = 0; c < layout.length; c++) {
    var cell = document.createElement('span');
    cell.className = layout.charAt(c) === 'd' ? 'ch' : 'sc';
    cell.textContent = layout.charAt(c) === 'd' ? '0' : layout.charAt(c);
    timerEl.appendChild(cell);
    cells.push(cell);
  }

  function pad2(n) { return (n < 10 ? '0' : '') + n; }

  function formatTime(ms) {
    ms = Math.max(0, Math.min(MAX_MS, Math.floor(ms)));
    var minutes = Math.floor(ms / 60000);
    var rest = ms % 60000;
    return pad2(minutes) + ':' + pad2(Math.floor(rest / 1000)) + '.' + pad2(Math.floor((rest % 1000) / 10));
  }

  var shownTime = '';
  function showTime(ms) {
    var text = formatTime(ms);
    if (text === shownTime) { return; }
    shownTime = text;
    for (var i = 0; i < cells.length; i++) {
      cells[i].textContent = text.charAt(i);
    }
  }

  // ---- state ---------------------------------------------------------------
  var current = null;
  var raf = 0;

  function elapsed(d) {
    var base = Number(d.base_ms) || 0;
    if (d.phase === 'running' && typeof d.started_unix_ms === 'number') {
      base += Math.max(0, Date.now() - d.started_unix_ms);
    }
    return base;
  }

  function frame() {
    raf = 0;
    if (!current) { return; }
    showTime(elapsed(current));
    if (current.phase === 'running') {
      raf = window.requestAnimationFrame(frame);
    }
  }

  function applyScale(scale) {
    if (!(scale > 0.1 && scale <= 10)) { scale = 1; }
    var v = scale === 1 ? '' : 'scale(' + scale + ')';
    root.style.webkitTransform = v;
    root.style.transform = v;
  }

  function hexToRgb(hex) {
    return parseInt(hex.substr(1, 2), 16) + ', ' + parseInt(hex.substr(3, 2), 16) + ', ' + parseInt(hex.substr(5, 2), 16);
  }

  function applyAppearance(d) {
    if (typeof d.title === 'string') {
      titleEl.textContent = d.title; // textContent: never interpreted as HTML
    }
    if (isHexColor(d.accent)) {
      root.style.setProperty('--color-accent', d.accent);
      root.style.setProperty('--accent-rgb', hexToRgb(d.accent));
    }
    var op = Number(d.tile_opacity);
    if (d.tile_opacity !== undefined && op >= 0 && op <= 1) {
      var k = op / 0.85;
      root.style.setProperty('--card-alpha-start', String(Math.min(1, 0.94 * k)));
      root.style.setProperty('--card-alpha-end', String(Math.min(1, 0.7 * k)));
    }
    applyScale(urlScale > 0 ? urlScale : Number(d.scale));
  }

  function applyPlayer(p, data, tiles) {
    if (!data) { return; }
    p.name.textContent = typeof data.name === 'string' ? data.name : '';
    p.wins.textContent = String(Number(data.wins) || 0);
    var role = data.role === 'survivor' || data.role === 'killer' ? data.role : null;
    setClass(p.el, 'is-survivor', role === 'survivor');
    setClass(p.el, 'is-killer', role === 'killer');
    setClass(p.el, 'is-winner', data.winner === true);
    p.role.textContent = role === 'survivor' ? 'Survivor' : (role === 'killer' ? 'Killer' : '');
    var hasTime = typeof data.time_ms === 'number';
    p.time.textContent = hasTime ? formatTime(data.time_ms) : '--:--.--';
    setClass(p.time, 'is-empty', !hasTime);
    // badges switched off in the settings; the role badge also disappears once the match is complete
    setClass(p.winsBox, 'is-hidden', tiles.wins === false);
    setClass(p.roleBox, 'is-hidden', tiles.role === false || role === null);
    setClass(p.timeBox, 'is-hidden', tiles.time === false);
  }

  var hasState = false;
  function applyState(all) {
    var d = all && all.duel;
    if (!d || !d.players || d.players.length < 2) { return; }
    var tiles = d.tiles || {};
    applyAppearance(d);
    applyPlayer(panels[0], d.players[0], tiles);
    applyPlayer(panels[1], d.players[1], tiles);
    var complete = d.complete === true;
    var winner = typeof d.winner === 'number' ? d.winner : -1;
    setClass(panels[0].el, 'is-loser', complete && winner === 1);
    setClass(panels[1].el, 'is-loser', complete && winner === 0);
    setClass(root, 'is-complete', complete);
    setClass(root, 'phase-idle', d.phase === 'idle');
    setClass(root, 'phase-running', d.phase === 'running');
    setClass(root, 'phase-stopped', d.phase === 'stopped');
    statusEl.textContent = typeof d.status === 'string' ? d.status : '';
    current = d;
    if (raf) { window.cancelAnimationFrame(raf); raf = 0; }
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

  showTime(0);
  connect();
})();
