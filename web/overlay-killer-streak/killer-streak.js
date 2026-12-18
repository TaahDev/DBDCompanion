/* Killer streak overlay client. ES5 on purpose (OBS browser = older Chromium).
 * Query parameters:
 *   ?debug=1     show connection status (never use in the OBS source)
 *   ?token=…     access token if the app requires one
 *   ?scale=1.5   scale the overlay (overrides the scale from the app settings)
 *
 * State message: {"type":"state","data":{ …streak fields…, killer:{title, accent, scale,
 *   tile_opacity, tiles:{pb,total,avg}, portrait, portrait_frame, portrait_color, name, slug,
 *   current, pb, total, four_k, kills, avg, four_k_rate}}}  (AppView in crates/core)
 */
(function () {
  'use strict';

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

  // ---- appearance (comes with every state message) ----
  // The page is laid out for 740x110 px; a scale != 1 enlarges the drawing, so the OBS browser
  // source has to be sized to 740*scale x 110*scale. `?scale=` wins over the app setting.
  var urlScale = parseFloat(params.scale);
  var titleEl = document.getElementById('title');
  var portraitEl = document.getElementById('portrait');
  var portraitImg = document.getElementById('portrait-img');
  var avgEl = document.getElementById('avg');
  var tileEls = {};
  var tileNodes = root.querySelectorAll('[data-badge]');
  for (var t = 0; t < tileNodes.length; t++) {
    tileEls[tileNodes[t].getAttribute('data-badge')] = tileNodes[t];
  }

  function isHexColor(s) {
    return typeof s === 'string' && /^#[0-9a-fA-F]{6}$/.test(s);
  }

  function isSlug(s) {
    return typeof s === 'string' && /^[a-z][a-z-]*$/.test(s);
  }

  function setClass(el, name, on) {
    var has = (' ' + el.className + ' ').indexOf(' ' + name + ' ') >= 0;
    if (on && !has) {
      el.className += ' ' + name;
    } else if (!on && has) {
      el.className = el.className.replace(new RegExp('\\s*\\b' + name + '\\b', 'g'), '');
    }
  }

  function applyScale(scale) {
    if (!(scale > 0.1 && scale <= 10)) { scale = 1; }
    var v = scale === 1 ? '' : 'scale(' + scale + ')';
    root.style.webkitTransform = v;
    root.style.transform = v;
  }

  var shownSlug = null;

  function applyPortrait(d) {
    var show = d.portrait === true && isSlug(d.slug);
    portraitEl.hidden = !show;
    if (!show) { return; }
    if (shownSlug !== d.slug) {
      shownSlug = d.slug;
      portraitImg.src = '/assets/killers/' + d.slug + '.webp';
    }
    setClass(portraitEl, 'is-framed', d.portrait_frame !== false);
    portraitEl.style.background = (d.portrait_frame !== false && isHexColor(d.portrait_color)) ? d.portrait_color : '';
  }

  function applyAppearance(d) {
    if (typeof d.title === 'string') {
      titleEl.textContent = d.title; // textContent: never interpreted as HTML
    }
    if (isHexColor(d.accent)) {
      root.style.setProperty('--color-accent', d.accent);
    }
    var op = Number(d.tile_opacity);
    if (d.tile_opacity !== undefined && op >= 0 && op <= 1) {
      // Background opacity: 0.85 (the default) is the look of the design (gradient 0.94 -> 0.70).
      var k = op / 0.85;
      root.style.setProperty('--card-alpha-start', String(Math.min(1, 0.94 * k)));
      root.style.setProperty('--card-alpha-end', String(Math.min(1, 0.7 * k)));
    }
    if (d.tiles) {
      for (var name in tileEls) {
        if (Object.prototype.hasOwnProperty.call(tileEls, name)) {
          setClass(tileEls[name], 'is-hidden', d.tiles[name] === false);
        }
      }
    }
    applyPortrait(d);
    applyScale(urlScale > 0 ? urlScale : Number(d.scale));
  }

  function cssMs(name, fallback) {
    var v = parseFloat(window.getComputedStyle(document.documentElement).getPropertyValue(name));
    return isNaN(v) ? fallback : v;
  }
  var COUNT_MS = cssMs('--motion-count-ms', 450);

  // ---- value rendering ----------------------------------------------------
  var fields = {};
  var nodes = root.querySelectorAll('[data-field]');
  for (var i = 0; i < nodes.length; i++) {
    fields[nodes[i].getAttribute('data-field')] = {
      el: nodes[i],
      shown: null,
      raf: 0
    };
  }

  function easeOutCubic(t) { var u = 1 - t; return 1 - u * u * u; }

  function bump(el) {
    el.className = el.className.replace(/\s*\bbump\b/g, '');
    void el.offsetWidth; // restart the CSS animation
    el.className += ' bump';
  }

  function setField(name, target, animate) {
    var f = fields[name];
    if (!f || typeof target !== 'number' || isNaN(target)) { return; }
    if (f.shown === target) { return; }
    var from = f.shown === null ? target : f.shown;
    f.shown = target;
    if (f.raf) { window.cancelAnimationFrame(f.raf); f.raf = 0; }
    if (!animate || from === target) {
      f.el.textContent = String(target);
      return;
    }
    bump(f.el);
    var start = null;
    function step(ts) {
      if (start === null) { start = ts; }
      var t = Math.min(1, (ts - start) / COUNT_MS);
      f.el.textContent = String(Math.round(from + (target - from) * easeOutCubic(t)));
      if (t < 1) { f.raf = window.requestAnimationFrame(step); } else { f.raf = 0; }
    }
    f.raf = window.requestAnimationFrame(step);
  }

  var shownAvg = null;
  function setAverage(text, animate) {
    if (typeof text !== 'string' || !/^[0-9]+\.[0-9]+$/.test(text)) { return; }
    var label = text + 'K';
    if (shownAvg === label) { return; }
    shownAvg = label;
    avgEl.textContent = label;
    if (animate) { bump(avgEl); }
  }

  var hasState = false;
  var lastSlug = null;
  function applyState(data) {
    var d = data && data.killer;
    if (!d) { return; }
    // Another killer shows other numbers: jump to them instead of counting from the old killer.
    var animate = hasState && lastSlug === d.slug;
    lastSlug = d.slug;
    applyAppearance(d);
    setField('current', Number(d.current) || 0, animate);
    setField('pb', Number(d.pb) || 0, animate);
    setField('total', Number(d.total) || 0, animate);
    setAverage(d.avg, animate);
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
