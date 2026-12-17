/* Shared HTML components for the mobile shell. */
(function (root) {
  "use strict";

  const ICONS = {
    compass: '<circle cx="12" cy="12" r="9"/><polygon points="15.5,8.5 13.5,13.5 8.5,15.5 10.5,10.5"/>',
    message: '<path d="M4 5h16v11H9l-5 4z"/><path d="M8 9.5h8M8 12.5h5"/>',
    activity: '<polyline points="3,12 7,12 9.5,5 14,19 16.5,12 21,12"/>',
    monitor: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>',
    chevronR: '<polyline points="9,6 15,12 9,18"/>',
    chevron: '<polyline points="15,6 9,12 15,18"/>',
    x: '<path d="M6 6l12 12M18 6L6 18"/>',
    check: '<polyline points="5,12 10,17 19,7"/>',
    lock: '<rect x="5" y="10" width="14" height="10" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>',
    pause: '<path d="M9 5v14M15 5v14"/>',
    arrowUp: '<path d="M12 19V5"/><polyline points="6,11 12,5 18,11"/>',
    eye: '<path d="M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6z"/><circle cx="12" cy="12" r="2.5"/>',
    wifiOff: '<path d="M4 4l16 16M8.5 9.5A11 11 0 0 1 20 12M4 12a11 11 0 0 1 2.2-2.5M12 19h.01"/>',
    globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.5 2.5 15.5 0 18M12 3c-2.5 2.5-2.5 15.5 0 18"/>',
    undo: '<path d="M9 7L4 12l5 5"/><path d="M4 12h9a6 6 0 0 1 6 6"/>',
    coins: '<ellipse cx="12" cy="7" rx="7" ry="3"/><path d="M5 7v5c0 1.7 3.1 3 7 3s7-1.3 7-3V7"/><path d="M5 12v5c0 1.7 3.1 3 7 3s7-1.3 7-3v-5"/>',
    fingerprint: '<path d="M12 4a8 8 0 0 1 8 8M4 12a8 8 0 0 1 5-7.4"/><path d="M8 12a4 4 0 0 1 8 0v2M12 12v5M8 14c0 2.5-.5 4.5-1.5 6M16 15c0 2-.4 3.8-1 5.5"/>',
  };

  function esc(value) {
    return String(value === null || value === undefined ? "" : value)
      .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;").replace(/'/g, "&#39;");
  }

  function icon(name, size) {
    const px = size || 20;
    return `<svg class="icon" width="${px}" height="${px}" viewBox="0 0 24 24" ` +
      `fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" ` +
      `stroke-linejoin="round" aria-hidden="true">${ICONS[name] || ""}</svg>`;
  }

  function avatar(face, size, state) {
    const M = root.HutchModels;
    const resident = M.residentForFace(face);
    const color = M.RESIDENT_COLORS[resident];
    const px = size || 22;
    const shapes = {
      capsule: `<rect x="7" y="4" width="10" height="16" rx="5" fill="${color}"/>`,
      bean: `<ellipse cx="12" cy="12" rx="7" ry="8" fill="${color}"/>`,
      drop: `<path d="M12 4C8.5 8.5 6 11.5 6 14.5a6 6 0 0 0 12 0C18 11.5 15.5 8.5 12 4z" fill="${color}"/>`,
      hex: `<polygon points="12,3 20,7.5 20,16.5 12,21 4,16.5 4,7.5" fill="${color}"/>`,
      shield: `<path d="M12 3l8 3v6c0 5-4 8-8 9-4-1-8-4-8-9V6z" fill="${color}"/>`,
      orb: `<circle cx="12" cy="12" r="7.5" fill="${color}"/>`,
      pebble: `<rect x="5" y="6" width="14" height="12" rx="6" fill="${color}"/>`,
      triangle: `<polygon points="12,4 21,20 3,20" fill="${color}"/>`,
    };
    const rings = {
      working: "var(--color-success)",
      waiting: "var(--color-warning)",
      blocked: "var(--color-error)",
      asleep: "var(--color-text-tertiary)",
    };
    const ring = rings[state]
      ? `<circle cx="12" cy="12" r="11" fill="none" stroke="${rings[state]}" stroke-width="1.8"/>`
      : "";
    const eyes = state === "asleep"
      ? '<path d="M8 11.5h2M14 11.5h2" stroke="#09090b" stroke-width="1.2" stroke-linecap="round"/>'
      : '<circle cx="9.5" cy="11.3" r="1.2" fill="#09090b"/><circle cx="14.5" cy="11.3" r="1.2" fill="#09090b"/>';
    return `<svg class="avatar" width="${px}" height="${px}" viewBox="0 0 24 24" aria-hidden="true">${ring}${shapes[resident]}${eyes}</svg>`;
  }

  function statusDot(tone) {
    return `<span class="dot dot-${tone || "neutral"}" aria-hidden="true"></span>`;
  }

  function offlineBanner(state) {
    if (state.online !== false) return "";
    const M = root.HutchModels;
    const synced = state.lastSynced
      ? M.clockTime(new Date(state.lastSynced).toISOString()) : "not yet";
    return `<div class="offline-banner" role="status">${icon("wifiOff", 18)}` +
      `<div><strong>Your computer is unreachable</strong>` +
      `<span>Last synced ${esc(synced)} · actions wait</span></div></div>`;
  }

  function emptyState(iconName, title, body) {
    return `<div class="empty-state"><div class="empty-icon">${icon(iconName, 26)}</div>` +
      `<h2>${esc(title)}</h2><p>${esc(body)}</p></div>`;
  }

  function topHeader(title) {
    return `<header class="topbar root-header"><h1>${esc(title)}</h1>` +
      `<div class="header-right"></div></header>`;
  }

  function subHeader(title, action) {
    return `<header class="topbar sub-header">` +
      `<button class="icon-btn" type="button" data-action="${action || "back"}" ` +
      `aria-label="Back">${icon("chevron", 20)}</button>` +
      `<div class="sub-title">${esc(title)}</div>` +
      `<div class="header-right"></div></header>`;
  }

  root.HutchUI = { esc, icon, avatar, statusDot, offlineBanner, emptyState, topHeader, subHeader };
})(typeof window !== "undefined" ? window : globalThis);
