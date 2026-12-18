'use strict';
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
const state = {
  session: null, missions: [], totals: {}, sources: [], recent: [], filter: { days: 30, q: '', source: '' },
  stored: 0, filtered: {}, detail: null, currentId: '', details: new Map(), cursor: 0, playing: false, raf: 0,
  videoHud: false, loading: false, chartGeo: null,
  compareId: '', compareDetail: null,
  media: null, galleryFilter: { days: 30, source: '' }, mediaOpen: null, videoVariant: 0,
  cloud: false, providers: [], live: null, liveTimer: 0, sheet: { target: 'history', days: 30, source: '' }, renderGen: 0, mediaAt: 0, focusReturn: null,
};
const esc = (v) => String(v ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const attr = (v) => esc(v);
const clock = (s) => {
  if (!Number.isFinite(s) || s < 0) s = 0;
  const t = Math.round(s), h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), sec = t % 60;
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}` : `${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}`;
};
const fmtDist = (m) => !Number.isFinite(m) ? '—' : m >= 1000 ? `${(m / 1000).toLocaleString('es-ES', { maximumFractionDigits: 2, minimumFractionDigits: 1 })} km` : `${Math.round(m)} m`;
const fmtAlt = (v) => Number.isFinite(v) ? `${v.toLocaleString('es-ES', { maximumFractionDigits: 1 })} m` : '—';
const fmtSpeed = (v) => Number.isFinite(v) ? `${v.toLocaleString('es-ES', { maximumFractionDigits: 1 })} m/s` : '—';
const fmtBatt = (v) => Number.isFinite(v) ? `${Math.round(v)} %` : '—';
const fmtAge = (v) => Number.isFinite(v) ? `${Math.round(v)} ms` : '—';
const fmtBytes = (n) => n >= 1048576 ? `${(n / 1048576).toFixed(1)} MB` : n >= 1024 ? `${Math.round(n / 1024)} KB` : `${n} B`;
const fmtDate = (m) => {
  if (!Number.isFinite(m.start) || m.start < 946684800) return m.date || '—';
  try {
    return new Intl.DateTimeFormat('es-ES', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' }).format(new Date(m.start * 1000));
  } catch { return m.date || '—'; }
};
const fmtStamp = (t) => {
  if (!Number.isFinite(t) || t < 946684800) return '—';
  try {
    return new Intl.DateTimeFormat('es-ES', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(new Date(t * 1000));
  } catch { return '—'; }
};
const fmtDateParts = (m) => {
  if (!Number.isFinite(m.start) || m.start < 946684800) return { day: '--', mon: '', rest: m.date || '' };
  const d = new Date(m.start * 1000);
  return { day: String(d.getDate()).padStart(2, '0'), mon: new Intl.DateTimeFormat('es-ES', { month: 'short' }).format(d).replace('.', ''), rest: `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}` };
};
let toastTimer;
function toast(message) {
  const el = $('#toast'); if (!el) return;
  el.textContent = message; el.classList.remove('hidden');
  clearTimeout(toastTimer); toastTimer = setTimeout(() => el.classList.add('hidden'), 3600);
}
async function api(path, options = {}) {
  const opts = { method: options.method || 'GET', credentials: 'same-origin', headers: {} };
  if (options.body !== undefined) { opts.headers['Content-Type'] = 'application/json'; opts.body = JSON.stringify(options.body); }
  const res = await fetch(path, opts);
  if (res.status === 401) { showLogin(); throw new Error('unauthorized'); }
  const type = res.headers.get('content-type') || '';
  const data = type.includes('application/json') ? await res.json() : await res.text();
  if (!res.ok) { const err = new Error(typeof data === 'string' ? data : (data.error || `HTTP ${res.status}`)); err.status = res.status; err.data = data; throw err; }
  return data;
}
function applyBrand() {
  $$('.brand-sub').forEach((el) => { el.textContent = state.cloud ? 'Cometapp Cloud' : 'panel local'; });
  document.title = state.cloud ? 'Cometa · Panel en la nube' : 'Cometa · Panel local';
}
function showLogin(session) {
  if (session && (session.cloud || session.scope === 'cloud')) state.cloud = true;
  if (session && Array.isArray(session.providers)) state.providers = session.providers;
  state.session = null; state.details.clear(); stopLive(); stopPlay();
  closeModal(); closeFilterSheet(); openDrawer(false);
  $('#app').classList.add('hidden'); $('#login').classList.remove('hidden');
  const form = $('#login-form'); const cloud = $('#cloud-login');
  if (cloud) cloud.classList.toggle('hidden', !state.cloud);
  if (form) form.classList.toggle('hidden', !!state.cloud);
  applyBrand();
  if (state.cloud) {
    const next = encodeURIComponent(location.pathname + location.search + location.hash || '/');
    const providers = state.providers;
    const gh = $('#login-github'); if (gh) { gh.classList.toggle('hidden', !providers.includes('github')); gh.href = `/auth/github?next=${next}`; }
    const go = $('#login-google'); if (go) { go.classList.toggle('hidden', !providers.includes('google')); go.href = `/auth/google?next=${next}`; }
    const dev = $('#login-dev'); if (dev) { dev.classList.toggle('hidden', !providers.includes('dev')); dev.href = `/auth/dev?next=${next}`; }
    const err = $('#cloud-error'); if (err) err.textContent = providers.length ? '' : 'El inicio de sesión aún no está disponible.';
    return;
  }
  const pair = new URLSearchParams(location.search).get('pair');
  if (pair && /^[0-9]{6}$/.test(pair)) { const input = $('#pair-code'); input.value = `${pair.slice(0, 3)} ${pair.slice(3)}`; input.focus(); }
}
function showApp() { applyBrand(); $('#login').classList.add('hidden'); $('#app').classList.remove('hidden'); }
function sessionCard() {
  const s = state.session || {}; const local = !!s.local; const cloud = !!s.cloud;
  const host = location.host || '127.0.0.1';
  const user = s.user || {};
  const account = user.email || user.name || s.device || '';
  const top = $('#device-card');
  if (top) top.innerHTML = cloud
    ? `<b>Tu cuenta</b><span class="scope">${esc(account)}</span>`
    : `<b>Este equipo</b><span class="scope">${esc(host)}</span>`;
  const el = $('#session-card'); if (!el) return;
  if (local) {
    el.innerHTML = '<b>Sesión local</b><span class="low">Solo lectura</span>';
    return;
  }
  const name = cloud ? (user.name || user.email || 'Cuenta en la nube') : (s.device || 'Dispositivo de la red');
  const sub = cloud ? (user.email && user.name ? user.email : 'Cuenta en la nube') : 'Sesión emparejada';
  el.innerHTML = `<b>${esc(name)}</b><span class="low">${esc(sub)}</span> <button class="link-btn" id="logout-btn" type="button">${cloud ? 'Cerrar sesión' : 'Desconectar'}</button>${cloud ? ' <button class="link-btn danger-link" id="delete-account-btn" type="button">Eliminar cuenta</button>' : ''}`;
  const b = $('#logout-btn'); if (b) b.onclick = async () => { try { await api('/api/logout', { method: 'POST', body: {} }); location.reload(); } catch (e) { toast('No se pudo desconectar'); } };
  const del = $('#delete-account-btn'); if (del) del.onclick = async () => {
    if (!confirm('¿Eliminar tu cuenta y todos tus vuelos sincronizados? Esta acción no se puede deshacer.')) return;
    try { await api('/api/account', { method: 'DELETE', body: {} }); location.reload(); } catch (e) { toast('No se pudo eliminar la cuenta'); }
  };
}
function onHistoryRoute() { return location.hash === '#/' || location.hash === '' || location.hash === '#'; }
function renderHistoryIfHere() { if (onHistoryRoute()) return renderHistory(); }
function renderSources() {
  const el = $('#sources'); if (!el) return;
  const active = state.filter.source;
  el.innerHTML = `<div class="nav-group">Fuentes</div>` + state.sources.map((s) =>
    `<div class="source-row ${active === s.name ? 'active' : ''}" data-source="${attr(s.name)}"><span>${esc(s.name)}</span><span>${s.count}</span></div>`).join('');
  $$('.source-row', el).forEach((row) => row.addEventListener('click', () => {
    state.filter.source = state.filter.source === row.dataset.source ? '' : row.dataset.source;
    if (location.hash !== '#/' && location.hash !== '#') { location.hash = '#/'; return; }
    loadList().then(renderHistoryIfHere).catch(() => toast('No se pudo filtrar el historial'));
  }));
}
function navActive(key) {
  $$('[data-nav]').forEach((a) => a.classList.toggle('active', a.dataset.nav === key));
}
function setCrumb(parts) {
  $('#crumb').innerHTML = parts.map((p, i) => i === parts.length - 1 ? `<b>${esc(p)}</b>` : `${esc(p)} <span class="low">/</span>`).join(' ');
}
function updateNetChip() {
  const el = $('#net-chip'); if (el) el.textContent = location.host || '127.0.0.1';
}
function setTop(primaryLabel, onClick) {
  const el = $('#top-actions');
  el.innerHTML = (primaryLabel ? `<button class="btn primary" id="top-primary" type="button">${esc(primaryLabel)}</button>` : '') +
    `<span class="chip">Solo lectura</span><span class="chip net" id="net-chip"></span>`;
  updateNetChip();
  const b = $('#top-primary'); if (b) b.onclick = onClick;
}
async function loadList() {
  const p = new URLSearchParams(); p.set('days', String(state.filter.days)); p.set('limit', '200'); if (state.filter.q.trim()) p.set('q', state.filter.q.trim()); if (state.filter.source) p.set('source', state.filter.source);
  const data = await api('/api/missions?' + p.toString());
  state.missions = data.missions || []; state.totals = data.totals || {}; state.filtered = data.filtered || data.totals || {}; state.stored = Number.isFinite(data.stored) ? data.stored : (state.totals.missions || state.missions.length); state.sources = data.sources || []; state.recent = data.recent_incidents || [];
  renderSources(); sessionCard();
}
async function fetchDetail(id) {
  if (!id) return null;
  if (state.details.has(id)) return state.details.get(id);
  const d = await api('/api/missions/' + encodeURIComponent(id));
  state.details.set(id, d); return d;
}
// Barras dinámicas por CSSOM (la CSP no permite atributos style en el HTML).
function applyBars(root = document) {
  $$('[data-w]', root).forEach((el) => { el.style.width = `${Math.max(0, Math.min(100, Number(el.dataset.w) || 0))}%`; });
  $$('[data-h]', root).forEach((el) => { el.style.height = `${Math.max(0, Math.min(100, Number(el.dataset.h) || 0))}%`; });
}

function routePoints(detail) {
  const pts = [];
  for (const line of detail.route || []) for (const p of line) if (Array.isArray(p) && p.length === 2) pts.push(p);
  return pts;
}
function projectRoutes(routeLists, w = 800, h = 400) {
  const pts = [];
  for (const list of routeLists) for (const line of list || []) for (const p of line) if (Array.isArray(p) && p.length === 2) pts.push(p);
  if (!pts.length) return null;
  let minLat = Infinity, maxLat = -Infinity, minLon = Infinity, maxLon = -Infinity;
  for (const [lat, lon] of pts) { if (lat < minLat) minLat = lat; if (lat > maxLat) maxLat = lat; if (lon < minLon) minLon = lon; if (lon > maxLon) maxLon = lon; }
  const midLat = (minLat + maxLat) / 2, cos = Math.cos(midLat * Math.PI / 180);
  const spanX = Math.max((maxLon - minLon) * cos, 1e-6), spanY = Math.max(maxLat - minLat, 1e-6);
  const pad = 0.16, scale = Math.min(w * (1 - pad * 2) / spanX, h * (1 - pad * 2) / spanY);
  const cx = (minLon + maxLon) / 2, cy = (minLat + maxLat) / 2;
  const proj = ([lat, lon]) => [w / 2 + (lon - cx) * cos * scale, h / 2 - (lat - cy) * scale];
  const bounds = [minLat, maxLat, minLon, maxLon];
  return { proj, pts, bounds };
}
function projectPoints(detail) { return projectRoutes([detail.route]); }
function mapSvg(detail, id = 'main-map') {
  const p = projectPoints(detail); if (!p) return '<div class="empty">Sin posición GPS en este vuelo</div>';
  const lines = (detail.route || []).map((line) => line.map(p.proj));
  const paths = lines.filter((l) => l.length > 1).map((l) => `<polyline points="${l.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' ')}" fill="none" stroke="#2aa7ff" stroke-width="2.4" stroke-linejoin="round" stroke-linecap="round" pathLength="1" class="route-line"/>`).join('');
  const start = p.proj(p.pts[0]), end = p.proj(p.pts[p.pts.length - 1]);
  const sample = sampleAt(detail, state.cursor);
  const cur = sample && sample.lat !== undefined ? p.proj([sample.lat, sample.lon]) : null;
  const curSvg = cur ? `<g id="${id}-cursor" transform="translate(${cur[0].toFixed(1)} ${cur[1].toFixed(1)})"><circle r="10" fill="none" stroke="#050607" stroke-width="5"/><circle r="10" fill="none" stroke="#9dd4ff" stroke-width="2.2"/><circle r="4.5" fill="#f7f9fa"/></g>` : '';
  return `<svg viewBox="0 0 800 400" preserveAspectRatio="xMidYMid meet" role="img" aria-label="Recorrido del vuelo">
    <g opacity=".55"><path d="M0 0h800v400H0z" fill="url(#dots)"/></g>
    <defs><pattern id="dots" width="18" height="18" patternUnits="userSpaceOnUse"><circle cx="1.2" cy="1.2" r="1.1" fill="#333a44"/></pattern></defs>
    ${paths}
    <circle cx="${start[0].toFixed(1)}" cy="${start[1].toFixed(1)}" r="5" fill="#8ed7b4" stroke="#050607" stroke-width="2"/>
    <circle cx="${end[0].toFixed(1)}" cy="${end[1].toFixed(1)}" r="4" fill="#c7cdd6" stroke="#050607" stroke-width="2"/>
    ${curSvg}
  </svg>`;
}
function multiMapSvg(entries, selectedId) {
  if (!entries.length) return '<div class="empty">Todavía no hay recorridos con GPS.</div>';
  const p = projectRoutes(entries.map((e) => e.route));
  if (!p) return '<div class="empty">Todavía no hay recorridos con GPS.</div>';
  let selected = null;
  const chunks = [];
  for (const e of entries) {
    const isSel = e.id === selectedId;
    for (const line of e.route || []) {
      const pts2 = line.map(p.proj);
      if (pts2.length < 2) continue;
      if (isSel && !selected) selected = pts2;
      const pts = pts2.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' ');
      const cls = (isSel ? 'route-line ' : '') + 'map-route';
      chunks.push(`<polyline points="${pts}" fill="none" stroke="${isSel ? '#2aa7ff' : '#676c74'}" stroke-width="${isSel ? 2.4 : 1.5}" opacity="${isSel ? 1 : 0.82}" stroke-linejoin="round" stroke-linecap="round" pathLength="1" class="${cls}" data-route-mission="${attr(e.id)}"><title>${esc(e.title)}</title></polyline>`);
    }
  }
  const paths = chunks.join('');
  let dots = '';
  if (selected) {
    const s = selected[0], e = selected[selected.length - 1];
    dots = `<circle cx="${s[0].toFixed(1)}" cy="${s[1].toFixed(1)}" r="5" fill="#8ed7b4" stroke="#050607" stroke-width="2"/><circle cx="${e[0].toFixed(1)}" cy="${e[1].toFixed(1)}" r="4" fill="#c7cdd6" stroke="#050607" stroke-width="2"/>`;
  }
  return `<svg viewBox="0 0 800 400" preserveAspectRatio="xMidYMid meet" role="img" aria-label="Recorridos de las misiones">
    <g opacity=".55"><path d="M0 0h800v400H0z" fill="url(#dots)"/></g>
    <defs><pattern id="dots" width="18" height="18" patternUnits="userSpaceOnUse"><circle cx="1.2" cy="1.2" r="1.1" fill="#333a44"/></pattern></defs>
    ${paths}${dots}
  </svg>`;
}
function sampleAt(detail, t) {
  const rows = detail.samples_data || []; if (!rows.length) return null;
  let lo = 0, hi = rows.length - 1;
  while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (rows[mid].t <= t) lo = mid; else hi = mid - 1; }
  let a = rows[lo], b = rows[lo + 1];
  if (!a) return rows[Math.max(0, Math.min(rows.length - 1, lo))];
  if (b && b.t - a.t <= 5 && b.t > a.t) {
    const f = Math.max(0, Math.min(1, (t - a.t) / (b.t - a.t)));
    const mix = (x, y) => x !== undefined && y !== undefined ? x + (y - x) * f : (f < .5 ? x : y);
    return { t, lat: mix(a.lat, b.lat), lon: mix(a.lon, b.lon), alt: mix(a.alt, b.alt), batt: mix(a.batt, b.batt), speed: mix(a.speed, b.speed), age: mix(a.age, b.age) };
  }
  return a;
}
function series(detail, key) {
  return (detail.samples_data || []).filter((s) => s[key] !== undefined && Number.isFinite(s[key])).map((s) => [s.t, s[key]]);
}
function niceExtent(values, pad = 0.1) {
  let min = Math.min(...values), max = Math.max(...values);
  if (!Number.isFinite(min) || !Number.isFinite(max)) return [0, 1];
  if (min === max) { min -= 1; max += 1; }
  const d = (max - min) * pad; return [min - d, max + d];
}
const CH = { w: 400, h: 140, padL: 8, padR: 8, padT: 10, padB: 16 };
function chartGeo(detail, compare) {
  const dur = Math.max(detail.duration_s || 0, compare ? compare.duration_s || 0 : 0, 1);
  const ext = {};
  for (const key of ['alt', 'batt', 'age']) {
    const vals = series(detail, key).map((d) => d[1]);
    if (compare) for (const v of series(compare, key)) vals.push(v[1]);
    ext[key] = vals.length ? niceExtent(vals) : [0, 1];
  }
  return { dur, ext };
}
function chartX(t, dur) { return CH.padL + (Math.max(0, Math.min(dur, t)) / Math.max(dur, 1e-6)) * (CH.w - CH.padL - CH.padR); }
function chartY(v, ext) { return CH.padT + (1 - (v - ext[0]) / (ext[1] - ext[0])) * (CH.h - CH.padT - CH.padB); }
function tracePath(data, dur, ext) {
  let d = '', open = false;
  for (let i = 0; i < data.length; i++) {
    const [t, v] = data[i]; const gap = i > 0 && t - data[i - 1][0] > 5;
    if (gap) open = false;
    d += `${open ? 'L' : 'M'}${chartX(t, dur).toFixed(1)} ${chartY(v, ext).toFixed(1)} `; open = true;
  }
  return d;
}
function chartSvg(detail, key, color, cursor) {
  const geo = state.chartGeo || chartGeo(detail, null);
  const data = series(detail, key);
  if (!data.length) return `<svg viewBox="0 0 ${CH.w} ${CH.h}" data-chart="${key}"><text x="${CH.w / 2}" y="${CH.h / 2}" fill="#a6b1c0" font-size="11" text-anchor="middle">Sin datos</text></svg>`;
  const ext = geo.ext[key], dur = geo.dur;
  const grid = [0.25, 0.5, 0.75].map((f) => `<line x1="${CH.padL}" x2="${CH.w - CH.padR}" y1="${(CH.padT + f * (CH.h - CH.padT - CH.padB)).toFixed(1)}" y2="${(CH.padT + f * (CH.h - CH.padT - CH.padB)).toFixed(1)}" stroke="#2b3038" stroke-width=".6" opacity=".55"/>`).join('');
  const curX = chartX(cursor, dur).toFixed(1);
  const s = sampleAt(detail, cursor); const cv = s && s[key] !== undefined ? s[key] : null;
  const curY = cv !== null ? chartY(cv, ext).toFixed(1) : null;
  return `<svg viewBox="0 0 ${CH.w} ${CH.h}" preserveAspectRatio="none" data-chart="${key}" role="img" aria-label="${key}">
    ${grid}<path d="${tracePath(data, dur, ext)}" fill="none" stroke="${color}" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/>
    <line class="chart-cursor" data-key="${key}" x1="${curX}" x2="${curX}" y1="${CH.padT}" y2="${CH.h - CH.padB}" stroke="#c7cdd6" stroke-width="1" stroke-dasharray="2 3" opacity=".75"/>
    ${curY !== null ? `<circle class="chart-dot" data-key="${key}" data-series="a" cx="${curX}" cy="${curY}" r="3.6" fill="${color}" stroke="#050607" stroke-width="1.4"/>` : ''}
    <text x="${CH.padL}" y="${CH.h - 4}" fill="#a6b1c0" font-size="11">${clock(0)}</text>
    <text x="${CH.w - CH.padR}" y="${CH.h - 4}" fill="#a6b1c0" font-size="11" text-anchor="end">${clock(Math.round(dur) === Math.round(detail.duration_s || 0) ? detail.duration_s || 0 : dur)}</text>
  </svg>`;
}
function compareSvg(detail, compare, key, color, cursor) {
  const geo = state.chartGeo || chartGeo(detail, compare);
  const a = series(detail, key), b = series(compare, key);
  if (!a.length && !b.length) return chartSvg(detail, key, color, cursor);
  const ext = geo.ext[key], dur = geo.dur;
  const grid = [0.25, 0.5, 0.75].map((f) => `<line x1="${CH.padL}" x2="${CH.w - CH.padR}" y1="${(CH.padT + f * (CH.h - CH.padT - CH.padB)).toFixed(1)}" y2="${(CH.padT + f * (CH.h - CH.padT - CH.padB)).toFixed(1)}" stroke="#2b3038" stroke-width=".6" opacity=".55"/>`).join('');
  const curX = chartX(cursor, dur).toFixed(1);
  const dot = (s, which, fill) => { const v = s && s[key] !== undefined ? s[key] : null; return v === null ? '' : `<circle class="chart-dot" data-key="${key}" data-series="${which}" cx="${curX}" cy="${chartY(v, ext).toFixed(1)}" r="3.6" fill="${fill}" stroke="#050607" stroke-width="1.4"/>`; };
  const endLabel = Math.round(dur) === Math.round(detail.duration_s || 0) ? (detail.duration_s || 0) : dur;
  return `<svg viewBox="0 0 ${CH.w} ${CH.h}" preserveAspectRatio="none" data-chart="${key}" role="img" aria-label="${key}">
    ${grid}
    <path d="${tracePath(a, dur, ext)}" fill="none" stroke="${color}" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/>
    <path d="${tracePath(b, dur, ext)}" fill="none" stroke="#c7cdd6" stroke-width="1.4" stroke-dasharray="4 3" stroke-linejoin="round" stroke-linecap="round"/>
    <line class="chart-cursor" data-key="${key}" x1="${curX}" x2="${curX}" y1="${CH.padT}" y2="${CH.h - CH.padB}" stroke="#c7cdd6" stroke-width="1" stroke-dasharray="2 3" opacity=".75"/>
    ${dot(sampleAt(detail, cursor), 'a', color)}${dot(sampleAt(compare, cursor), 'b', '#c7cdd6')}
    <text x="${CH.padL}" y="${CH.h - 4}" fill="#a6b1c0" font-size="11">${clock(0)}</text>
    <text x="${CH.w - CH.padR}" y="${CH.h - 4}" fill="#a6b1c0" font-size="11" text-anchor="end">${clock(endLabel)}</text>
  </svg>`;
}
function chartBlock(detail, key, title, color, cursor, big = false, compare = null) {
  const geo = state.chartGeo || chartGeo(detail, compare);
  const data = series(detail, key); const vals = data.map((d) => d[1]);
  if (compare && (key === 'alt' || key === 'batt')) {
    const both = vals.concat(series(compare, key).map((d) => d[1]));
    const s = sampleAt(detail, cursor), sc = sampleAt(compare, cursor);
    const val = (v) => v === undefined || v === null ? '—' : key === 'alt' ? fmtAlt(v) : fmtBatt(v);
    const max = both.length ? Math.max(...both) : null, min = both.length ? Math.min(...both) : null;
    const sub = max === null ? '' : key === 'batt' ? `mín. ${val(min)}` : `máx. ${val(max)}`;
    const bVal = sc && sc[key] !== undefined ? val(sc[key]) : '—';
    return `<div class="chart ${big ? 'big' : ''}" data-chart-block="${key}">
      <header><strong>${title}</strong><span>${sub}</span></header>
      <div class="chart-val"><b>${val(s && s[key])}</b><span class="mono low">B ${bVal}</span></div>
      ${compareSvg(detail, compare, key, color, cursor)}
    </div>`;
  }
  const s = sampleAt(detail, cursor); const cur = s && s[key] !== undefined ? s[key] : null;
  const max = vals.length ? Math.max(...vals) : null, min = vals.length ? Math.min(...vals) : null;
  const val = (v) => v === null ? '—' : key === 'alt' ? fmtAlt(v) : key === 'batt' ? fmtBatt(v) : fmtAge(v);
  let sub = ''; if (max !== null) sub = key === 'batt' ? `mín. ${val(min)}` : `máx. ${val(max)}`;
  return `<div class="chart ${big ? 'big' : ''}" data-chart-block="${key}">
    <header><strong>${title}</strong><span>${sub}</span></header>
    <div class="chart-val"><b>${val(cur)}</b></div>
    ${chartSvg(detail, key, color, cursor)}
  </div>`;
}
function historyTable(missions) {
  if (!missions.length) return '<div class="empty">No hay misiones para este filtro.</div>';
  const table = `<table class="table"><thead><tr><th>Fecha</th><th>Misión</th><th class="hide-m">Fuente</th><th>Duración</th><th>Recorrido</th><th class="hide-m">Altitud máx.</th><th>Batería</th><th>Incid.</th></tr></thead><tbody>` +
    missions.map((m) => {
      const d = fmtDateParts(m);
      const batt = Number.isFinite(m.min_battery) ? `<span class="battery"><i><b data-w="${Math.max(0, Math.min(100, m.min_battery))}"></b></i>${Math.round(m.min_battery)} %</span>` : '—';
      const inc = Number(m.incidents) > 0 ? `<span class="inc">${esc(Number(m.incidents))}</span>` : `<span class="inc zero">—</span>`;
      return `<tr data-mission="${attr(m.id)}"><td class="date">${esc(d.day)} ${esc(d.mon)} ${esc(d.rest)}</td><td class="name">${esc(m.title)}</td><td class="hide-m">${esc(m.source)}</td><td class="mono">${clock(m.duration_s)}</td><td>${fmtDist(m.distance_m)}</td><td class="hide-m">${fmtAlt(m.max_alt_m)}</td><td>${batt}</td><td>${inc}</td></tr>`;
    }).join('') + '</tbody></table>';
  const list = `<div class="mission-list">` + missions.map((m) => {
    const d = fmtDateParts(m);
    const batt = Number.isFinite(m.min_battery) ? `${Math.round(m.min_battery)} %` : '—';
    const inc = Number(m.incidents) > 0 ? `<span class="inc">${esc(Number(m.incidents))}</span>` : '<span class="inc zero">—</span>';
    return `<div class="mission-row" data-mission="${attr(m.id)}"><div class="mdate"><b>${esc(d.day)}</b><span>${esc(d.mon)}</span></div><div class="mbody"><b>${esc(m.title)}</b><span>${clock(m.duration_s)} · ${fmtDist(m.distance_m)} · ${batt}</span></div>${inc}</div>`;
  }).join('') + '</div>';
  return `<div class="table-wrap">${table}</div>${list}`;
}
function exportMission(id) {
  if (!id) { toast('No hay misiones para exportar'); return; }
  fetchDetail(id).then((d) => {
    const wanted = (d.files_data || []).filter((f) => f.kind === 'pdf' || f.kind === 'geojson');
    if (!wanted.length) { toast('Esta misión no tiene PDF ni GeoJSON; usa Exportar en la app.'); return; }
    for (const f of wanted) { const a = document.createElement('a'); a.href = `/api/file/${encodeURIComponent(id)}/${f.kind}`; a.download = f.name; document.body.appendChild(a); a.click(); a.remove(); }
  }).catch(() => toast('No se pudo exportar'));
}
function exportDetail() {
  if (!state.detail) return;
  const id = state.detail.id, wanted = (state.detail.files_data || []).filter((f) => f.kind === 'pdf' || f.kind === 'geojson');
  if (!wanted.length) { toast('Esta misión no tiene PDF ni GeoJSON; usa Exportar en la app.'); return; }
  for (const f of wanted) { const a = document.createElement('a'); a.href = `/api/file/${encodeURIComponent(id)}/${f.kind}`; a.download = f.name; document.body.appendChild(a); a.click(); a.remove(); }
}
function daysSeg(id, current) {
  return `<div class="seg days-desktop" id="${id}" role="group" aria-label="Rango"><button type="button" data-days="7" aria-pressed="${current === 7}" class="${current === 7 ? 'on' : ''}">7 d</button><button type="button" data-days="30" aria-pressed="${current === 30}" class="${current === 30 ? 'on' : ''}">30 d</button><button type="button" data-days="0" aria-pressed="${!current}" class="${!current ? 'on' : ''}">Todo</button></div>`;
}
async function renderHistory() {
  const gen = ++state.renderGen;
  navActive('history'); setCrumb(['Historial', 'Misiones']);
  stopPlay();
  const latest = state.missions.find((m) => m.has_gps) || state.missions[0] || null;
  setTop(latest ? 'Exportar' : null, () => exportMission(latest && latest.id));
  const withGps = state.missions.filter((m) => m.has_gps);
  const entries = [];
  await Promise.all(withGps.map(async (m) => {
    try { const d = await fetchDetail(m.id); if (routePoints(d).length) entries.push({ id: m.id, title: m.title, route: d.route }); } catch (e) {}
  }));
  if (gen !== state.renderGen) return;
  const t = state.totals, f = state.filtered || t;
  const totalDur = Number.isFinite(t.duration_s) ? clock(t.duration_s) : '—', totalDist = fmtDist(t.distance_m || 0);
  const filterDur = Number.isFinite(f.duration_s) ? clock(f.duration_s) : '—', filterDist = fmtDist(f.distance_m || 0);
  const view = $('#view');
  const sel = entries.find((e) => e.id === (latest && latest.id)) || entries[0];
  const mapCard = `<div class="card"><div class="card-head"><h2>Mapa de misiones</h2><span class="meta">${state.filter.days ? 'últimos ' + state.filter.days + ' días' : 'todo'} · ${entries.length} recorridos</span></div>
    <div class="map-box">${multiMapSvg(entries, sel && sel.id)}<div class="map-label">${entryCount(entries)}</div><div class="map-legend"><span class="legend-route">━ ${esc(sel ? sel.title : 'Recorrido')}</span><span class="low">━ Otros recorridos</span></div></div></div>`;
  const activity = state.missions.slice(0, 12).slice().reverse().map((m) => Math.max(12, Math.min(100, Math.round((m.duration_s || 0) / 60 * 8 + 12))));
  const batt = state.missions.filter((m) => Number.isFinite(m.min_battery)).slice(0, 8).slice().reverse();
  const battMin = batt.length ? Math.min(...batt.map((m) => m.min_battery)) : null;
  const battAvg = batt.length ? batt.reduce((a, m) => a + m.min_battery, 0) / batt.length : null;
  const battCard = batt.length ? `<div class="card"><div class="card-head"><h2>Batería mínima</h2><span class="meta">${batt.length} misiones</span></div>
    <div class="kpi"><b>${Math.round(battMin)} %</b><span>media ${Math.round(battAvg)} %</span></div>
    <div class="activity">${batt.map((m) => `<i data-h="${Math.max(4, Math.min(100, m.min_battery))}"></i>`).join('')}</div></div>` : '';
  const right = `<div class="stack">
    <div class="card"><div class="card-head"><h2>Resumen</h2><span class="meta">${state.filter.days ? 'últimos ' + state.filter.days + ' días' : 'todo'}</span></div>
      <div class="kpis"><div class="kpi"><b>${f.missions || 0}</b><span>misiones</span></div><div class="kpi"><b>${filterDur}</b><span>en el aire</span></div><div class="kpi"><b>${filterDist}</b><span>recorridos</span></div><div class="kpi"><b>${state.sources.length}</b><span>fuentes</span></div></div></div>
    <div class="card hidden" id="live-card"></div>
    <div class="card"><div class="card-head"><h2>Actividad</h2><span class="meta">${state.missions.length} misiones</span></div>
      <div class="activity">${activity.map((h) => `<i data-h="${h}"></i>`).join('') || '<span class="low">Sin datos</span>'}</div></div>
    <div class="card"><div class="card-head"><h2>Incidencias recientes</h2><span class="meta">${state.recent.length}</span></div>
      ${state.recent.length ? state.recent.map((r) => `<div class="incident-row" data-mission="${attr(r.mission_id)}"><div><div class="text-red">${esc(r.label)}</div><div class="low">${esc(r.mission)}</div></div><span class="when">${clock(r.start_s)}</span></div>`).join('') : '<div class="low">Sin incidencias registradas.</div>'}</div>
    ${battCard}
  </div>`;
  view.innerHTML = `<div class="row-head"><div><h1>Historial de misiones</h1><p class="sub">${t.missions || 0} misiones guardadas · ${totalDur} en el aire · ${totalDist} recorridos</p></div>
    <div class="row-actions">${daysSeg('days-seg', state.filter.days)}<button class="btn filters-mobile" id="open-filters" type="button">Filtros</button></div></div>
    <div class="layout"><div class="stack">${mapCard}
      <div class="card"><div class="card-head"><h2>Últimas misiones</h2><span class="meta">${state.missions.length} visibles</span></div>${historyTable(state.missions)}</div>
    </div>${right}</div>`;
  applyBars(view);
  $$('#days-seg button').forEach((b) => b.onclick = () => { state.filter.days = Number(b.dataset.days) || 0; loadList().then(renderHistoryIfHere).catch(() => toast('No se pudo filtrar')); });
  const fb = $('#open-filters'); if (fb) fb.onclick = () => openFilterSheet('history');
  $$('[data-mission]', view).forEach((row) => row.onclick = () => { location.hash = '#/vuelo/' + encodeURIComponent(row.dataset.mission); });
  $$('.map-route', view).forEach((el) => el.addEventListener('click', () => { location.hash = '#/vuelo/' + encodeURIComponent(el.dataset.routeMission); }));
  startLive();
}
function entryCount(entries) { return `${entries.length} ${entries.length === 1 ? 'recorrido' : 'recorridos'}`; }

function defaultCursor(d) {
  if (Number.isFinite(d.peak_age_s) && Number.isFinite(d.peak_age_ms) && d.peak_age_ms > 0) return d.peak_age_s;
  return 0;
}
function chartPointFor(detail, key, t) {
  const geo = state.chartGeo; if (!geo) return null;
  const ext = geo.ext[key];
  const s = sampleAt(detail, t); const v = s && s[key] !== undefined ? s[key] : null;
  const last = (detail.samples_data || []).length ? detail.samples_data[detail.samples_data.length - 1].t : 0;
  if (t > last + 0.001) return { x: null, y: null };
  return { x: chartX(t, geo.dur), y: v === null ? null : chartY(v, ext) };
}
function setCursor(t, fromVideo = false) {
  const d = state.detail; if (!d) return;
  const dur = Math.max(0, d.duration_s || 0);
  state.cursor = Math.max(0, Math.min(dur, Number.isFinite(t) ? t : 0));
  if (!fromVideo) { const v = $('#mission-video'); if (v && !v.paused && Math.abs(v.currentTime - state.cursor) > 0.25) { try { v.currentTime = state.cursor; } catch (e) {} } }
  updateCursorUi();
}
function updateCursorUi() {
  const d = state.detail; if (!d) return;
  const t = state.cursor, s = sampleAt(d, t) || {};
  const slider = $('#cursor-slider'); if (slider) slider.value = String(t);
  $$('.js-time').forEach((el) => el.textContent = clock(t));
  const setText = (sel, text) => $$(sel).forEach((el) => el.textContent = text);
  setText('.js-cur-alt', s.alt !== undefined ? fmtAlt(s.alt) : '—');
  setText('.js-cur-batt', s.batt !== undefined ? fmtBatt(s.batt) : '—');
  setText('.js-cur-age', s.age !== undefined ? fmtAge(s.age) : '—');
  setText('.js-cur-speed', s.speed !== undefined ? fmtSpeed(s.speed) : '—');
  const inc = (d.incidents_data || []).find((e) => t >= e.start_s && t <= e.end_s);
  setText('.js-cur-inc', inc ? inc.label : 'Sin incidencia en este instante');
  const proj = projectPoints(d);
  $$('g[id$="-cursor"]').forEach((g) => {
    if (!proj || s.lat === undefined) { g.style.display = 'none'; return; }
    g.style.display = ''; const [x, y] = proj.proj([s.lat, s.lon]); g.setAttribute('transform', `translate(${x.toFixed(1)} ${y.toFixed(1)})`);
  });
  if (!state.chartGeo) return;
  const detailB = state.compareDetail && state.compareDetail.id !== d.id ? state.compareDetail : null;
  ['alt', 'batt', 'age'].forEach((key) => {
    const pt = chartPointFor(d, key, t);
    if (pt && pt.x !== null) {
      $$(`.chart-cursor[data-key="${key}"]`).forEach((line) => { line.setAttribute('x1', pt.x.toFixed(1)); line.setAttribute('x2', pt.x.toFixed(1)); });
    }
    $$(`.chart-dot[data-key="${key}"]`).forEach((dot) => {
      const which = dot.dataset.series === 'b' ? 'b' : 'a';
      const target = which === 'b' ? detailB : d;
      if (!target) { dot.style.display = 'none'; return; }
      const p = chartPointFor(target, key, t);
      if (!p || p.x === null || p.y === null) { dot.style.display = 'none'; return; }
      dot.style.display = ''; dot.setAttribute('cx', p.x.toFixed(1)); dot.setAttribute('cy', p.y.toFixed(1));
    });
  });
}
function metricsHtml(d) {
  return `<div class="metrics">
    <div class="metric"><span>Duración</span><b>${clock(d.duration_s)}</b></div>
    <div class="metric"><span>Recorrido</span><b>${fmtDist(d.distance_m)}</b></div>
    <div class="metric"><span>Altitud máx.</span><b>${fmtAlt(d.max_alt_m)}</b></div>
    <div class="metric"><span>Vel. máx.</span><b>${fmtSpeed(d.max_speed_ms)}</b></div>
    <div class="metric"><span>Batería mín.</span><b>${fmtBatt(d.min_battery)}</b></div>
    <div class="metric"><span>Muestras</span><b>${esc(Number(d.samples) || 0)}</b></div>
  </div>`;
}
function filesHtml(d) {
  const files = d.files_data || [];
  const label = (f) => f.kind === 'json' ? 'JSON' : f.kind === 'csv' ? 'CSV' : f.kind === 'pdf' ? 'PDF' : f.kind === 'geojson' ? 'GEO' : 'MP4';
  const rows = files.map((f) => `<a class="file-row" href="/api/file/${encodeURIComponent(d.id)}/${attr(f.kind)}" download="${attr(f.name)}">
    <span class="ext">${label(f)}</span><span class="fname">${esc(f.name)}</span><span class="fsize">${fmtBytes(f.size)} ↓</span></a>`);
  const hasVideo = files.some((f) => f.kind === 'video-clean' || f.kind === 'video-hud');
  let note = '';
  if (!hasVideo) {
    rows.push(`<div class="file-row pending"><span class="ext">MP4</span><span class="fname">vuelo-${esc(d.id)}.mp4</span><span class="fsize">no generado · se genera en la app</span></div>`);
    note = '<p class="file-note">El MP4 se genera en la app después del vuelo.</p>';
  }
  if (!rows.length) return '<div class="low">Sin archivos descargables.</div>';
  return `<div class="files">${rows.join('')}</div>${note}`;
}
function incidentsHtml(d) {
  const list = d.incidents_data || [];
  if (!list.length) return '<div class="low">Despegue, recorrido y aterrizaje sin incidencias.</div>';
  return list.slice(0, 6).map((e) => `<div class="incident-card" data-start="${esc(Number(e.start_s) || 0)}"><b>${esc(e.label)} · ${clock(e.start_s)}</b><span>${e.start_s === e.end_s ? `Instante ${clock(e.start_s)}.` : `Intervalo ${clock(e.start_s)} – ${clock(e.end_s)}.`}</span></div>`).join('');
}
function sideMissionHtml(d) {
  const inc = (d.incidents_data || []).length;
  const peak = Number.isFinite(d.peak_age_ms) ? `<button class="peak-btn" data-peak="${esc(Number(d.peak_age_s) || 0)}"><span>Edad máxima de telemetría</span><b>${fmtAge(d.peak_age_ms)} · ${clock(d.peak_age_s || 0)}</b></button>` : '';
  return `<div class="card"><div class="card-head"><h2>Instante seleccionado</h2><span class="meta"><span class="js-time">${clock(state.cursor)}</span> / ${clock(d.duration_s)}</span></div>
    <div class="big-time js-time">${clock(state.cursor)}</div>
    <div class="low mono tiny">t = ${state.cursor.toFixed(3)} s · muestra ${Math.round((sampleAt(d, state.cursor) || {}).t ?? state.cursor)} de ${esc(Number(d.samples) || 0)}</div>
    <div class="telemetry"><div><span>Altitud</span><b class="js-cur-alt">—</b></div><div><span>Batería</span><b class="js-cur-batt">—</b></div><div><span>Edad telemetría</span><b class="js-cur-age">—</b></div></div>
    <p class="low hint">Mueve el cursor sobre el recorrido o las gráficas. <span class="js-cur-inc"></span></p>
    ${peak}
  </div>
  <div class="card"><div class="card-head"><h2>Incidencias</h2><span class="meta">${inc}</span></div>${incidentsHtml(d)}</div>
  <div class="card"><div class="card-head"><h2>Archivos</h2><span class="meta">${(d.files_data || []).length} elementos</span></div>${filesHtml(d)}</div>`;
}
async function renderMission() {
  const gen = ++state.renderGen;
  const hash = location.hash.replace(/^#\/?/, '');
  const parts = hash.split('/'); const requested = parts[1] ? decodeURIComponent(parts[1]) : '';
  if (!state.missions.length) await loadList();
  if (gen !== state.renderGen) return;
  const fallback = state.missions.find((m) => m.has_gps) || state.missions[0];
  const id = requested || state.currentId || (fallback && fallback.id);
  if (!id) { $('#view').innerHTML = '<div class="empty">No hay misiones guardadas todavía.</div>'; return; }
  let d;
  try { d = await fetchDetail(id); } catch (e) { if (e.message !== 'unauthorized') toast('No se pudo cargar la misión'); return; }
  if (gen !== state.renderGen) return;
  const changed = state.currentId !== d.id || !state.detail || state.detail.id !== d.id;
  state.detail = d; state.currentId = d.id;
  if (changed) { state.cursor = defaultCursor(d); state.compareId = ''; state.compareDetail = null; }
  if (state.compareId && (!state.compareDetail || state.compareDetail.id === d.id)) {
    if (state.compareId === d.id) { state.compareId = ''; state.compareDetail = null; }
    else { try { state.compareDetail = await fetchDetail(state.compareId); } catch (e) { state.compareId = ''; state.compareDetail = null; } }
  }
  if (gen !== state.renderGen) return;
  const cmp = state.compareId && state.compareDetail && state.compareDetail.id !== d.id ? state.compareDetail : null;
  if (!cmp) { state.compareId = ''; state.compareDetail = null; }
  state.chartGeo = chartGeo(d, cmp);
  navActive('flight'); setCrumb(['Historial', d.title]); setTop('Exportar PDF y GeoJSON', exportDetail);
  stopLive();
  const view = $('#view');
  const videos = d.videos || [];
  const hasClean = videos.some((v) => v.kind === 'video-clean');
  const hasHud = videos.some((v) => v.kind === 'video-hud');
  const kind = (!state.videoHud || !hasHud) && hasClean ? 'video-clean' : (hasHud ? 'video-hud' : 'video-clean');
  const videoCard = (hasClean || hasHud) ? `<div class="card"><div class="card-head"><h2>Vídeo</h2><span class="meta">${esc(d.source)}</span></div>
    ${(hasClean && hasHud) ? `<div class="seg mb" id="hud-seg" role="group" aria-label="Versión del vídeo"><button type="button" data-hud="0" aria-pressed="${!state.videoHud}" class="${!state.videoHud ? 'on' : ''}">Limpia</button><button type="button" data-hud="1" aria-pressed="${state.videoHud}" class="${state.videoHud ? 'on' : ''}">HUD</button></div>` : ''}
    <div class="video-wrap"><video id="mission-video" controls playsinline preload="metadata" src="/api/file/${encodeURIComponent(d.id)}/${kind}"></video></div></div>` : '';
  const mapCard = `<div class="card"><div class="card-head"><h2>Recorrido</h2><span class="meta">${fmtDist(d.distance_m)} · ${esc(Number(d.samples) || 0)} muestras · 1 Hz</span></div>
    <div class="map-box tall" id="map-wrap">${mapSvg(d, 'mission-map')}<div class="map-label">${d.has_gps ? 'Recorrido GPS' : 'Sin posición GPS'}</div><div class="map-legend"><span class="legend-route">━ Recorrido</span></div></div></div>`;
  const slider = `<div class="slider-row"><button class="play-btn ghost" id="play-btn" type="button" aria-label="Reproducir">${state.playing ? '❚❚' : '▶'}</button><span class="mono low">${clock(0)}</span><input id="cursor-slider" type="range" min="0" max="${Math.max(0.001, d.duration_s || 0)}" step="0.01" value="${state.cursor}"><span class="mono js-time">${clock(state.cursor)}</span><span class="mono low">${clock(d.duration_s)}</span></div>`;
  const others = state.missions.filter((m) => m.id !== d.id);
  const compareSel = `<div class="compare-bar"><label for="compare-select">Comparar</label><select id="compare-select" aria-label="Comparar con otra misión"><option value="">Ninguna misión</option>${others.map((m) => `<option value="${attr(m.id)}" ${state.compareId === m.id ? 'selected' : ''}>${esc(m.title)} · ${esc(fmtStamp(m.start))}</option>`).join('')}</select>${cmp ? `<span class="low mono tiny">${esc(d.title)} vs ${esc(cmp.title)}</span>` : ''}</div>`;
  const charts = `<div class="card"><div class="card-head"><h2>Telemetría</h2><span class="meta">cursor común en <span class="js-time">${clock(state.cursor)}</span></span></div>
    ${compareSel}
    <div class="charts">${chartBlock(d, 'alt', 'Altitud (m)', '#9dd4ff', state.cursor, false, cmp)}${chartBlock(d, 'batt', 'Batería (%)', '#8ed7b4', state.cursor, false, cmp)}${chartBlock(d, 'age', 'Antigüedad de telemetría (ms)', '#ff9288', state.cursor)}</div>
    ${cmp ? `<div class="compare-legend"><span><i class="la"></i>${esc(d.title)}</span><span><i class="lb"></i>${esc(cmp.title)}</span></div>` : ''}</div>`;
  const body = `<div class="layout"><div class="stack">${videoCard}${mapCard}${slider}${charts}</div><div class="stack">${sideMissionHtml(d)}</div></div>`;
  const back = `<a class="link-btn back-link" href="#/">← Volver al historial</a>`;
  view.innerHTML = `${back}<div class="row-head"><div><h1>${esc(d.title)}</h1><p class="sub">${esc(fmtDate(d))} · ${esc(d.source)} · ${esc(Number(d.samples) || 0)} muestras · 1 Hz</p></div></div>${metricsHtml(d)}${body}`;
  applyBars(view);
  bindMission(d, cmp);
  updateCursorUi();
}
function bindMission(d, cmp) {
  const slider = $('#cursor-slider');
  if (slider) slider.addEventListener('input', () => setCursor(Number(slider.value)));
  const play = $('#play-btn');
  if (play) play.onclick = () => togglePlay(d);
  $$('.chart svg[data-chart]').forEach((svg) => svg.addEventListener('click', (ev) => {
    const rect = svg.getBoundingClientRect(); if (!rect.width) return;
    const frac = Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width));
    setCursor(frac * (state.chartGeo ? state.chartGeo.dur : (d.duration_s || 0)));
  }));
  $$('.incident-card, .incident-row').forEach((el) => el.addEventListener('click', () => {
    const start = Number(el.dataset.start);
    if (el.dataset.start !== undefined && Number.isFinite(start)) { setCursor(start); return; }
    const m = (el.textContent || '').match(/(\d{1,2}):(\d{2})/); if (m) setCursor(Number(m[1]) * 60 + Number(m[2]));
  }));
  $$('.peak-btn').forEach((b) => b.addEventListener('click', () => setCursor(Number(b.dataset.peak))));
  $$('#hud-seg button').forEach((b) => b.onclick = () => {
    state.videoHud = b.dataset.hud === '1'; const old = state.cursor; renderMission().then(() => { setCursor(old); const v = $('#mission-video'); if (v) v.currentTime = old; });
  });
  const cmpSel = $('#compare-select');
  if (cmpSel) cmpSel.onchange = async () => {
    const id = cmpSel.value;
    state.compareId = id; state.compareDetail = null;
    if (id) {
      try {
        const detail = await fetchDetail(id);
        if (state.compareId !== id) return;
        state.compareDetail = detail;
      } catch (e) {
        if (state.compareId === id) state.compareId = '';
        toast('No se pudo cargar la misión');
        return;
      }
    }
    if (state.compareId === id && location.hash.startsWith('#/vuelo')) await renderMission();
  };
  const video = $('#mission-video');
  if (video) {
    video.addEventListener('timeupdate', () => { if (!video.paused && !video.seeking) setCursor(video.currentTime, true); });
    video.addEventListener('error', () => toast('No se pudo cargar el vídeo.'));
  }
}
function stopPlay() { if (state.raf) cancelAnimationFrame(state.raf); state.raf = 0; state.playing = false; const b = $('#play-btn'); if (b) b.textContent = '▶'; }
function togglePlay(d) {
  const video = $('#mission-video');
  if (video) { if (video.paused) video.play().catch(() => toast('No se pudo reproducir el vídeo')); else video.pause(); return; }
  if (state.playing) { stopPlay(); return; }
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) { setCursor(Math.min(d.duration_s || 0, 194)); return; }
  state.playing = true; const b = $('#play-btn'); if (b) b.textContent = '❚❚';
  const dur = Math.max(0.001, d.duration_s || 1); const startAt = performance.now() - (state.cursor / dur) * 7200;
  const tick = (now) => {
    if (!state.playing) return;
    const phase = ((now - startAt) % 7200 + 7200) % 7200;
    setCursor(phase / 7200 * dur);
    state.raf = requestAnimationFrame(tick);
  };
  state.raf = requestAnimationFrame(tick);
}

// ---------------------------------------------------------------------------
// Galería de medios (vídeos, fotos y avistamientos) — solo lectura.
// ---------------------------------------------------------------------------
async function loadMedia(force = false) {
  if (state.media && !force && Date.now() - state.mediaAt < 10000) return state.media;
  state.media = await api('/api/media');
  state.mediaAt = Date.now();
  return state.media;
}
function filteredMedia() {
  const items = (state.media && state.media.items) || [];
  const g = state.galleryFilter;
  const now = Date.now() / 1000;
  return items.filter((i) => {
    if (g.days && !(Number.isFinite(i.time) && i.time >= now - g.days * 86400)) return false;
    if (g.source && i.source !== g.source) return false;
    return true;
  });
}
function mediaSources() {
  const set = new Set();
  for (const i of (state.media && state.media.items) || []) if (i.source) set.add(i.source);
  return Array.from(set).sort();
}
function emptyShelf(kind) {
  if (kind === 'video') return 'Todavía no hay vídeos de misión. Cuando la app grabe un vuelo aparecerá aquí.';
  if (kind === 'photo') return 'Todavía no hay fotos. Pulsa P en la cabina para guardar una.';
  return 'Todavía no hay avistamientos guardados. La visión los archiva cuando detecta fauna.';
}
function videoCardHtml(i) {
  return `<button type="button" class="gal-card" data-kind="video" data-media="${attr(i.id)}"><span class="gal-thumb"><span class="play" aria-hidden="true">▶</span><span class="duration">${clock(i.duration_s)}</span></span><span class="gal-meta"><b>${esc(i.title || 'Vídeo')}</b><span>${fmtStamp(i.time)} · ${esc(i.source || '—')}</span></span></button>`;
}
function photoCardHtml(i) {
  return `<button type="button" class="gal-card" data-kind="photo" data-media="${attr(i.id)}"><span class="gal-thumb"><img src="${attr(i.thumb_url)}" alt="Foto del ${esc(fmtStamp(i.time))}" loading="lazy"></span><span class="gal-meta"><b>${esc(i.mission || 'Foto')}</b><span>${fmtStamp(i.time)}</span></span></button>`;
}
function sightingCardHtml(i) {
  const conf = Number.isFinite(i.confidence) ? `${Math.round(i.confidence * 100)} %` : '—';
  return `<button type="button" class="gal-card" data-kind="sighting" data-media="${attr(i.id)}"><span class="gal-thumb"><img src="${attr(i.thumb_url)}" alt="Avistamiento del ${esc(fmtStamp(i.time))}" loading="lazy"><span class="badge">${conf}</span></span><span class="gal-meta"><b>${esc(i.model || 'Avistamiento')}</b><span>${fmtStamp(i.time)} · ${esc(i.source || i.origin || '—')}</span></span></button>`;
}
function shelf(title, kind, items, cardFn) {
  const body = items.length ? `<div class="gal-grid">${items.map(cardFn).join('')}</div>` : `<div class="empty">${esc(emptyShelf(kind))}</div>`;
  return `<section class="card gal-section"><div class="gallery-head"><h2>${title}</h2><span class="meta">${items.length}</span></div>${body}</section>`;
}
async function renderGallery() {
  const gen = ++state.renderGen;
  navActive('gallery'); setCrumb(['Galería']); setTop(null);
  stopLive(); stopPlay();
  let mediaError = false;
  try { await loadMedia(); } catch (e) { if (e.message === 'unauthorized') return; mediaError = true; }
  if (gen !== state.renderGen) return;
  const view = $('#view');
  if (mediaError) {
    view.innerHTML = '<div class="row-head"><div><h1>Galería</h1><p class="sub">No se pudo leer la carpeta de medios.</p></div></div><div class="card"><div class="empty">No se pudo cargar la galería ahora mismo.<br><br><button class="btn" id="gallery-retry" type="button">Reintentar</button></div></div>';
    const retry = $('#gallery-retry'); if (retry) retry.onclick = () => { state.media = null; renderGallery(); };
    return;
  }
  const items = filteredMedia();
  const videos = items.filter((i) => i.kind === 'video');
  const photos = items.filter((i) => i.kind === 'photo');
  const sightings = items.filter((i) => i.kind === 'sighting');
  const g = state.galleryFilter;
  view.innerHTML = `<div class="row-head"><div><h1>Galería</h1><p class="sub">${videos.length} vídeos · ${photos.length} fotos · ${sightings.length} avistamientos · ${g.days ? 'últimos ' + g.days + ' días' : 'todo'}</p></div>
    <div class="row-actions">${daysSeg('gallery-days', g.days)}<button class="btn filters-mobile" id="open-filters" type="button">Filtros</button></div></div>
    <div class="stack">${shelf('Vídeos', 'video', videos, videoCardHtml)}${shelf('Fotos', 'photo', photos, photoCardHtml)}${shelf('Avistamientos', 'sighting', sightings, sightingCardHtml)}</div>`;
  const seg = $('#gallery-days');
  if (seg) $$('button', seg).forEach((b) => b.onclick = () => { state.galleryFilter.days = Number(b.dataset.days) || 0; renderGallery(); });
  const fb = $('#open-filters'); if (fb) fb.onclick = () => openFilterSheet('gallery');
  $$('.gal-card', view).forEach((card) => card.onclick = () => openMedia(card.dataset.media));
}
function findMedia(id) { return ((state.media && state.media.items) || []).find((i) => i.id === id) || null; }
function openMedia(id) {
  const item = findMedia(id); if (!item) return;
  if (!state.mediaOpen || state.mediaOpen.id !== item.id) state.videoVariant = 0;
  state.mediaOpen = item;
  const body = $('#media-modal-body');
  let title = 'Detalle', media = '', meta = '', actions = '';
  if (item.kind === 'video') {
    title = item.title || 'Vídeo';
    const variants = (item.variants && item.variants.length) ? item.variants : [{ kind: 'video-clean', url: item.url, name: item.name, size: item.size }];
    if (state.videoVariant >= variants.length) state.videoVariant = 0;
    const v = variants[state.videoVariant];
    const toggles = variants.length > 1 ? `<div class="seg mb" id="variant-seg">${variants.map((x, idx) => `<button type="button" data-variant="${idx}" class="${idx === state.videoVariant ? 'on' : ''}">${x.kind === 'video-hud' ? 'HUD' : 'Limpio'}</button>`).join('')}</div>` : '';
    media = `${toggles}<div class="modal-media"><video id="modal-video" controls playsinline preload="metadata" src="${attr(v.url)}"></video></div>`;
    meta = `<div class="modal-meta"><div><span>Fecha</span><b>${esc(fmtDate({ start: item.time, date: '' }))}</b></div><div><span>Duración</span><b>${clock(item.duration_s)}</b></div><div><span>Tamaño</span><b>${fmtBytes(item.size || 0)}</b></div><div><span>Misión</span><b>${esc(item.title || '—')}</b></div><div><span>Fuente</span><b>${esc(item.source || '—')}</b></div><div><span>Versión</span><b>${esc(v.name || '—')}</b></div></div>`;
    actions = item.mission_id ? `<a class="btn" href="#/vuelo/${encodeURIComponent(item.mission_id)}" id="media-vuelo">Abrir vuelo</a>` : '';
  } else if (item.kind === 'photo') {
    title = item.mission || 'Foto';
    media = `<div class="modal-media"><img src="${attr(item.url)}" alt="Foto del ${esc(fmtStamp(item.time))}"></div>`;
    meta = `<div class="modal-meta"><div><span>Fecha</span><b>${esc(fmtDate({ start: item.time, date: '' }))}</b></div><div><span>Misión</span><b>${esc(item.mission || '—')}</b></div><div><span>Tamaño</span><b>${fmtBytes(item.size || 0)}</b></div><div><span>Archivo</span><b>${esc(item.name)}</b></div><div><span>Fuente</span><b>${esc(item.source || '—')}</b></div></div>`;
    actions = item.mission_id ? `<a class="btn" href="#/vuelo/${encodeURIComponent(item.mission_id)}" id="media-vuelo">Abrir vuelo</a>` : '';
  } else {
    title = item.model || 'Avistamiento';
    const coords = Number.isFinite(item.lat) && Number.isFinite(item.lon) ? `${Number(item.lat).toFixed(5)}, ${Number(item.lon).toFixed(5)}` : 'Sin coordenada';
    media = `<div class="modal-media"><img src="${attr(item.url)}" alt="Avistamiento del ${esc(fmtStamp(item.time))}"></div>`;
    meta = `<div class="modal-meta"><div><span>Fecha</span><b>${esc(fmtStamp(item.time))}</b></div><div><span>Confianza</span><b>${Number.isFinite(item.confidence) ? Math.round(item.confidence * 100) + ' %' : '—'}</b></div><div><span>Modelo</span><b>${esc(item.model || '—')}</b></div><div><span>Fuente</span><b>${esc(item.source || '—')}</b></div><div><span>Origen</span><b>${esc(item.origin || '—')}</b></div><div><span>Coordenada</span><b>${esc(coords)}</b></div><div><span>Altura</span><b>${Number.isFinite(item.height_m) ? fmtAlt(item.height_m) : '—'}</b></div><div><span>Misión</span><b>${esc(item.mission || 'Sin misión')}</b></div></div>`;
    actions = item.mission_id ? `<a class="btn" href="#/vuelo/${encodeURIComponent(item.mission_id)}" id="media-vuelo">Abrir vuelo</a>` : '';
  }
  body.innerHTML = `<div class="modal-head"><h2 id="media-title">${esc(title)}</h2><button class="modal-close" id="media-close" type="button" aria-label="Cerrar">×</button></div>${media}${meta}<div class="modal-actions">${actions}<button class="btn ghost" id="media-close-2" type="button">Cerrar</button></div>`;
  if ($('#media-modal').classList.contains('hidden')) state.focusReturn = document.activeElement;
  $('#media-modal').classList.remove('hidden');
  const close = () => closeModal();
  const closeBtn = $('#media-close'); if (closeBtn) closeBtn.focus();
  $('#media-close').onclick = close; $('#media-close-2').onclick = close;
  const vuelo = $('#media-vuelo'); if (vuelo) vuelo.onclick = () => closeModal();
  $$('#variant-seg button').forEach((b) => b.onclick = () => { state.videoVariant = Number(b.dataset.variant) || 0; openMedia(id); });
}
function closeModal() {
  const v = $('#modal-video');
  if (v) { try { v.pause(); v.removeAttribute('src'); v.load(); } catch (e) {} }
  const m = $('#media-modal'); if (m) { const wasOpen = !m.classList.contains('hidden'); m.classList.add('hidden'); if (wasOpen && state.focusReturn && state.focusReturn.focus) state.focusReturn.focus(); }
  state.focusReturn = null;
  state.mediaOpen = null;
}
function openFilterSheet(target) {
  state.sheet.target = target;
  const f = target === 'gallery' ? state.galleryFilter : state.filter;
  state.sheet.days = f.days; state.sheet.source = f.source;
  state.sheet.focusReturn = document.activeElement;
  renderSheet();
  $('#filter-sheet').classList.remove('hidden');
  const on = $('#sheet-days button.on'); if (on) on.focus();
}
function closeFilterSheet() {
  const s = $('#filter-sheet'); if (!s) return;
  const wasOpen = !s.classList.contains('hidden');
  s.classList.add('hidden');
  if (wasOpen && state.sheet.focusReturn && state.sheet.focusReturn.focus) state.sheet.focusReturn.focus();
  state.sheet.focusReturn = null;
}
function renderSheet() {
  const sc = $('#sheet-days');
  if (sc) $$('button', sc).forEach((b) => { b.classList.toggle('on', Number(b.dataset.days) === state.sheet.days); b.onclick = () => { state.sheet.days = Number(b.dataset.days) || 0; renderSheet(); }; });
  const names = state.sheet.target === 'gallery' ? mediaSources() : state.sources.map((s) => s.name);
  const el = $('#sheet-sources');
  if (el) {
    el.innerHTML = [`<button type="button" data-source="" class="${!state.sheet.source ? 'on' : ''}">Todas</button>`].concat(names.map((n) => `<button type="button" data-source="${attr(n)}" class="${state.sheet.source === n ? 'on' : ''}">${esc(n)}</button>`)).join('');
    $$('button', el).forEach((b) => b.onclick = () => { state.sheet.source = b.dataset.source; renderSheet(); });
  }
}
function applyFilterSheet() {
  const f = state.sheet.target === 'gallery' ? state.galleryFilter : state.filter;
  f.days = state.sheet.days; f.source = state.sheet.source;
  const target = state.sheet.target;
  closeFilterSheet();
  if (target === 'gallery') renderGallery();
  else loadList().then(renderHistoryIfHere).catch(() => toast('No se pudo filtrar'));
}
async function refreshLiveCard() {
  const card = $('#live-card'); if (!card) return;
  try {
    const live = await api('/api/live');
    state.live = live;
    const fresh = live && live.updated && (Date.now() / 1000 - live.updated) < 8 && live.stage;
    if (!fresh) { card.classList.add('hidden'); return; }
    card.classList.remove('hidden');
    const linkLabel = { good: 'Bueno', fair: 'Regular', poor: 'Malo', unknown: 'Sin datos', off: 'Sin enlace' }[live.link] || '—';
    const wind = Number.isFinite(live.wind_ms) ? `${live.wind_ms} m/s` : (live.weather === 'off' ? 'Apagado' : 'Sin datos');
    const enaire = live.enaire === 'off' ? 'Apagado' : (live.enaire_label || 'Sin comprobar');
    const stage = live.stage === 'demo' ? 'Simulador' : live.stage === 'live' ? 'Enlace activo' : 'En tierra';
    card.innerHTML = `<div class="card-head"><h2>Cabina en vivo</h2><span class="meta">solo lectura</span></div>
      <p class="live-stage"><span class="live-dot ${attr(live.stage)}"></span>${esc(stage)}${live.method ? ' · ' + esc(live.method) : ''}</p>
      <div class="live-grid">
        <div><span>Batería</span><b>${live.battery !== null && live.battery !== undefined ? esc(String(live.battery)) + ' %' : '—'}</b></div>
        <div><span>Enlace</span><b>${esc(linkLabel)}</b></div>
        <div><span>Viento</span><b>${esc(wind)}</b></div>
        <div><span>ENAIRE</span><b>${esc(enaire)}</b></div>
      </div>
      <p class="file-note">Estado de la app; se actualiza solo. Sin controles de vuelo.</p>`;
  } catch (e) { card.classList.add('hidden'); }
}
function stopLive() { if (state.liveTimer) clearInterval(state.liveTimer); state.liveTimer = 0; }
function startLive() {
  stopLive();
  refreshLiveCard();
  state.liveTimer = setInterval(() => {
    if (location.hash === '' || location.hash === '#' || location.hash === '#/') refreshLiveCard(); else stopLive();
  }, 3000);
}
function openDrawer(open) {
  const side = $('#side'); if (!side) return;
  side.classList.toggle('open', open);
  const bd = $('#drawer-backdrop'); if (bd) bd.classList.toggle('hidden', !open);
  const btn = $('#menu-btn'); if (btn) btn.setAttribute('aria-expanded', open ? 'true' : 'false');
}

async function route() {
  if (!state.session || !state.session.authenticated) { showLogin(); return; }
  showApp(); sessionCard();
  const gen = ++state.renderGen;
  const hash = location.hash || '#/';
  stopPlay(); stopLive(); closeModal(); closeFilterSheet(); openDrawer(false);
  if (hash.startsWith('#/vuelo')) { await renderMission(); return; }
  if (hash.startsWith('#/reproductor') || hash.startsWith('#/graficas')) { const id = state.currentId ? '#/vuelo/' + encodeURIComponent(state.currentId) : '#/vuelo'; location.hash = id; return; }
  if (hash.startsWith('#/mapa')) { location.hash = '#/'; return; }
  if (hash.startsWith('#/galeria')) { await renderGallery(); return; }
  await loadList();
  if (gen !== state.renderGen) return;
  if (!state.missions.length && !state.stored) {
    navActive('history'); setCrumb(['Historial', 'Misiones']); setTop(null);
    const emptyText = state.cloud
      ? 'Todavía no hay vuelos en tu cuenta. Sincroniza una misión desde la app de Cometa y aparecerá aquí.'
      : 'Todavía no hay vuelos guardados en este equipo. Cuando Cometa guarde una misión aparecerá aquí.';
    $('#view').innerHTML = `<div class="card"><h1>Historial de misiones</h1><p class="sub">${esc(emptyText)}</p></div>`;
    return;
  }
  await renderHistory();
}

function bindChrome() {
  const search = $('#search');
  if (search) {
    let timer;
    search.addEventListener('input', () => {
      clearTimeout(timer); timer = setTimeout(async () => {
        state.filter.q = search.value;
        if (location.hash !== '#/' && location.hash !== '' && location.hash !== '#') { location.hash = '#/'; return; }
        try { await loadList(); await renderHistoryIfHere(); } catch (e) { if (e.message !== 'unauthorized') toast('No se pudo cargar el historial'); }
      }, 220);
    });
  }
  window.addEventListener('hashchange', () => { route().catch((e) => { if (e.message !== 'unauthorized') toast('Error al abrir la vista'); }); });
  const menu = $('#menu-btn'); if (menu) menu.onclick = () => openDrawer(!$('#side').classList.contains('open'));
  const bd = $('#drawer-backdrop'); if (bd) bd.onclick = () => openDrawer(false);
  $$('#side .nav-link').forEach((a) => a.addEventListener('click', () => openDrawer(false)));
  const fclose = $('#filter-close'); if (fclose) fclose.onclick = closeFilterSheet;
  const fbd = $('#filter-backdrop'); if (fbd) fbd.onclick = closeFilterSheet;
  const fapply = $('#filter-apply'); if (fapply) fapply.onclick = applyFilterSheet;
  const mbd = $('#media-backdrop'); if (mbd) mbd.onclick = closeModal;
  document.addEventListener('keydown', (ev) => {
    if (ev.key !== 'Escape') return;
    if (!$('#media-modal').classList.contains('hidden')) closeModal();
    else if (!$('#filter-sheet').classList.contains('hidden')) closeFilterSheet();
    else if ($('#side').classList.contains('open')) openDrawer(false);
  });
  if (search) search.addEventListener('focus', () => { if (window.matchMedia('(max-width: 900px)').matches) openDrawer(true); });
}

function bindLogin() {
  const form = $('#login-form');
  if (!form) return;
  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const err = $('#login-error'); err.textContent = '';
    const raw = $('#pair-code').value.replace(/\s+/g, '');
    if (!/^[0-9]{6}$/.test(raw)) { err.textContent = 'Escribe los 6 dígitos del código.'; return; }
    try {
      await api('/api/pair', { method: 'POST', body: { code: raw } });
      state.session = await api('/api/session');
      if (!state.session.authenticated) { err.textContent = 'El código no es válido.'; return; }
      showApp(); bindChromeOnce(); await loadList(); await route();
    } catch (e) {
      err.textContent = e.data && e.data.error === 'rate_limited' ? 'Demasiados intentos. Espera un minuto.' : 'Código incorrecto o caducado.';
    }
  });
  const input = $('#pair-code');
  if (input) input.addEventListener('input', () => {
    const digits = input.value.replace(/\D/g, '').slice(0, 6);
    input.value = digits.length > 3 ? `${digits.slice(0, 3)} ${digits.slice(3)}` : digits;
  });
}
let chromeBound = false;
function bindChromeOnce() { if (chromeBound) return; chromeBound = true; bindChrome(); }

async function boot() {
  bindLogin();
  try {
    const session = await api('/api/session');
    state.cloud = !!(session.cloud || session.scope === 'cloud');
    state.providers = Array.isArray(session.providers) ? session.providers : [];
    state.session = session;
    if (!session.authenticated) { showLogin(session); return; }
    showApp(); bindChromeOnce();
    await loadList();
    await route();
  } catch (e) { if (e.message !== 'unauthorized') showLogin(); }
}
document.addEventListener('DOMContentLoaded', boot);
