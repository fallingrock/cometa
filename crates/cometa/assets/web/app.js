'use strict';
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
const state = {
  session: null, missions: [], totals: {}, sources: [], recent: [], filter: { days: 30, q: '', source: '' }, stored: 0, filtered: {},
  detail: null, currentId: '', details: new Map(), cursor: 0, playing: false, raf: 0, videoHud: false, loading: false,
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
function showLogin() {
  $('#app').classList.add('hidden'); $('#login').classList.remove('hidden');
  const pair = new URLSearchParams(location.search).get('pair');
  if (pair && /^[0-9]{6}$/.test(pair)) { const input = $('#pair-code'); input.value = `${pair.slice(0, 3)} ${pair.slice(3)}`; input.focus(); }
}
function showApp() { $('#login').classList.add('hidden'); $('#app').classList.remove('hidden'); }
function sessionCard() {
  const s = state.session || {}; const local = !!s.local;
  const host = location.host || '127.0.0.1';
  const top = $('#device-card');
  if (top) top.innerHTML = `<b>Este equipo</b><span class="scope">${esc(host)}</span>`;
  const el = $('#session-card'); if (!el) return;
  if (local) {
    el.innerHTML = '<b>Sesión local</b><span class="low">Solo lectura</span>';
    return;
  }
  const name = s.device || 'Dispositivo de la red';
  el.innerHTML = `<b>${esc(name)}</b><span class="low">Sesión emparejada</span> <button class="link-btn" id="logout-btn">Desconectar</button>`;
  const b = $('#logout-btn'); if (b) b.onclick = async () => { try { await api('/api/logout', { method: 'POST', body: {} }); location.reload(); } catch (e) { toast('No se pudo desconectar'); } };
}
function renderSources() {
  const el = $('#sources'); if (!el) return;
  const active = state.filter.source;
  el.innerHTML = `<div class="nav-group">Fuentes</div>` + state.sources.map((s) =>
    `<div class="source-row ${active === s.name ? 'active' : ''}" data-source="${attr(s.name)}"><span>${esc(s.name)}</span><span>${s.count}</span></div>`).join('');
  $$('.source-row', el).forEach((row) => row.addEventListener('click', () => {
    const name = row.dataset.source; state.filter.source = state.filter.source === name ? '' : name;
    if (location.hash !== '#/' && location.hash !== '' && location.hash !== '#') location.hash = '#/';
    loadList().catch(() => toast('No se pudo filtrar el historial'));
  }));
}
function navActive(key) {
  $$('[data-nav]').forEach((a) => a.classList.toggle('active', a.dataset.nav === key));
}
function setCrumb(parts) {
  $('#top').innerHTML = `<div class="crumb">${parts.map((p, i) => i === parts.length - 1 ? `<b>${esc(p)}</b>` : `${esc(p)} <span class="low">/</span>`).join(' ')}</div>` +
    `<div class="top-actions"><span class="chip">Solo lectura</span>${state.session && state.session.local ? '' : '<span class="chip net">red local</span>'}<span class="chip net" id="net-chip"></span></div>`;
  updateNetChip();
}
function updateNetChip() {
  const el = $('#net-chip'); if (el) el.textContent = location.host || '127.0.0.1';
}
async function loadList() {
  const p = new URLSearchParams(); p.set('days', String(state.filter.days)); if (state.filter.q.trim()) p.set('q', state.filter.q.trim()); if (state.filter.source) p.set('source', state.filter.source);
  const data = await api('/api/missions?' + p.toString());
  state.missions = data.missions || []; state.totals = data.totals || {}; state.filtered = data.filtered || data.totals || {}; state.stored = Number.isFinite(data.stored) ? data.stored : (state.totals.missions || state.missions.length); state.sources = data.sources || []; state.recent = data.recent_incidents || [];
  renderSources(); sessionCard();
  if (location.hash === '' || location.hash === '#/' || location.hash === '#') renderHistory();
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
function projectPoints(detail, w = 800, h = 400) {
  const pts = routePoints(detail); if (!pts.length) return null;
  let minLat = Infinity, maxLat = -Infinity, minLon = Infinity, maxLon = -Infinity;
  for (const [lat, lon] of pts) { if (lat < minLat) minLat = lat; if (lat > maxLat) maxLat = lat; if (lon < minLon) minLon = lon; if (lon > maxLon) maxLon = lon; }
  const midLat = (minLat + maxLat) / 2, cos = Math.cos(midLat * Math.PI / 180);
  const spanX = Math.max((maxLon - minLon) * cos, 1e-6), spanY = Math.max(maxLat - minLat, 1e-6);
  const pad = 0.16, scale = Math.min(w * (1 - pad * 2) / spanX, h * (1 - pad * 2) / spanY);
  const cx = (minLon + maxLon) / 2, cy = (minLat + maxLat) / 2;
  const proj = ([lat, lon]) => [w / 2 + (lon - cx) * cos * scale, h / 2 - (lat - cy) * scale];
  return { proj, pts, bounds: [minLat, maxLat, minLon, maxLon] };
}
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
function chartSvg(detail, key, color, cursor) {
  const data = series(detail, key), dur = Math.max(detail.duration_s || 0, 1);
  const w = 400, h = 140, padL = 8, padR = 8, padT = 10, padB = 16;
  if (!data.length) return `<svg viewBox="0 0 ${w} ${h}" data-chart="${key}"><text x="${w / 2}" y="${h / 2}" fill="#a6b1c0" font-size="11" text-anchor="middle">Sin datos</text></svg>`;
  const vals = data.map((d) => d[1]), [min, max] = niceExtent(vals);
  const x = (t) => padL + (Math.max(0, Math.min(dur, t)) / dur) * (w - padL - padR);
  const y = (v) => padT + (1 - (v - min) / (max - min)) * (h - padT - padB);
  let d = '', open = false;
  for (let i = 0; i < data.length; i++) {
    const [t, v] = data[i]; const gap = i > 0 && t - data[i - 1][0] > 5;
    if (gap) open = false;
    d += `${open ? 'L' : 'M'}${x(t).toFixed(1)} ${y(v).toFixed(1)} `; open = true;
  }
  const s = sampleAt(detail, cursor); const cv = s && s[key] !== undefined ? s[key] : null;
  const curX = x(cursor).toFixed(1);
  const curY = cv !== null ? y(cv).toFixed(1) : null;
  const grid = [0.25, 0.5, 0.75].map((f) => `<line x1="${padL}" x2="${w - padR}" y1="${(padT + f * (h - padT - padB)).toFixed(1)}" y2="${(padT + f * (h - padT - padB)).toFixed(1)}" stroke="#2b3038" stroke-width=".6" opacity=".55"/>`).join('');
  return `<svg viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" data-chart="${key}" role="img" aria-label="${key}">
    ${grid}<path d="${d}" fill="none" stroke="${color}" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/>
    <line class="chart-cursor" data-key="${key}" x1="${curX}" x2="${curX}" y1="${padT}" y2="${h - padB}" stroke="#c7cdd6" stroke-width="1" stroke-dasharray="2 3" opacity=".75"/>
    ${curY !== null ? `<circle class="chart-dot" data-key="${key}" cx="${curX}" cy="${curY}" r="3.6" fill="${color}" stroke="#050607" stroke-width="1.4"/>` : ''}
    <text x="${padL}" y="${h - 4}" fill="#a6b1c0" font-size="9">${clock(0)}</text>
    <text x="${w - padR}" y="${h - 4}" fill="#a6b1c0" font-size="9" text-anchor="end">${clock(dur)}</text>
  </svg>`;
}
function chartBlock(detail, key, title, color, cursor, big = false) {
  const data = series(detail, key); const vals = data.map((d) => d[1]);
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
      const inc = m.incidents ? `<span class="inc">${m.incidents}</span>` : `<span class="inc zero">—</span>`;
      return `<tr data-mission="${attr(m.id)}"><td class="date">${esc(d.day)} ${esc(d.mon)} ${esc(d.rest)}</td><td class="name">${esc(m.title)}</td><td class="hide-m">${esc(m.source)}</td><td class="mono">${clock(m.duration_s)}</td><td>${fmtDist(m.distance_m)}</td><td class="hide-m">${fmtAlt(m.max_alt_m)}</td><td>${batt}</td><td>${inc}</td></tr>`;
    }).join('') + '</tbody></table>';
  const list = `<div class="mission-list">` + missions.map((m) => {
    const d = fmtDateParts(m);
    const batt = Number.isFinite(m.min_battery) ? `${Math.round(m.min_battery)} %` : '—';
    const inc = m.incidents ? `<span class="inc">${m.incidents}</span>` : '<span class="inc zero">—</span>';
    return `<div class="mission-row" data-mission="${attr(m.id)}"><div class="mdate"><b>${esc(d.day)}</b><span>${esc(d.mon)}</span></div><div class="mbody"><b>${esc(m.title)}</b><span>${clock(m.duration_s)} · ${fmtDist(m.distance_m)} · ${batt}</span></div>${inc}</div>`;
  }).join('') + '</div>';
  return `<div class="table-wrap">${table}</div>${list}`;
}
async function renderHistory() {
  navActive('history'); setCrumb(['Historial', 'Resumen']);
  const latest = state.missions.find((m) => m.has_gps) || state.missions[0] || null;
  let detail = null;
  if (latest) { try { detail = await fetchDetail(latest.id); } catch (e) {} }
  const t = state.totals, f = state.filtered || t;
  const totalDur = Number.isFinite(t.duration_s) ? clock(t.duration_s) : '—', totalDist = fmtDist(t.distance_m || 0);
  const filterDur = Number.isFinite(f.duration_s) ? clock(f.duration_s) : '—', filterDist = fmtDist(f.distance_m || 0);
  const view = $('#view');
  const latestCard = detail ? `<div class="card"><div class="card-head"><h2>Mapa de misiones</h2><span class="meta">${esc(detail.title)}</span></div><div class="map-box">${mapSvg(detail, 'hist-map')}<div class="map-label">${esc(latest.source)} · ${detail.has_gps ? 'recorrido' : 'sin GPS'}</div><div class="map-legend"><span class="legend-route">━ Recorrido</span></div></div></div>` : '';
  const activity = state.missions.slice(0, 12).slice().reverse().map((m) => Math.max(12, Math.min(100, Math.round((m.duration_s || 0) / 60 * 8 + 12))));
  const right = `<div class="stack">
    <div class="card"><div class="card-head"><h2>Resumen</h2><span class="meta">${state.filter.days ? 'últimos ' + state.filter.days + ' días' : 'todo'}</span></div>
      <div class="kpis"><div class="kpi"><b>${f.missions || 0}</b><span>misiones</span></div><div class="kpi"><b>${filterDur}</b><span>en el aire</span></div><div class="kpi"><b>${filterDist}</b><span>recorridos</span></div><div class="kpi"><b>${state.sources.length}</b><span>fuentes</span></div></div></div>
    <div class="card"><div class="card-head"><h2>Actividad</h2><span class="meta">${state.missions.length} misiones</span></div>
      <div class="activity">${activity.map((h) => `<i data-h="${h}"></i>`).join('') || '<span class="low">Sin datos</span>'}</div></div>
    <div class="card"><div class="card-head"><h2>Incidencias recientes</h2><span class="meta">${state.recent.length}</span></div>
      ${state.recent.length ? state.recent.map((r) => `<div class="incident-row" data-mission="${attr(r.mission_id)}"><div><div class="text-red">${esc(r.label)}</div><div class="low">${esc(r.mission)}</div></div><span class="when">${clock(r.start_s)}</span></div>`).join('') : '<div class="low">Sin incidencias registradas.</div>'}</div>
  </div>`;
  view.innerHTML = `<div class="row-head"><div><h1>Historial de misiones</h1><p class="sub">${t.missions || 0} misiones guardadas · ${totalDur} en el aire · ${totalDist} recorridos</p></div>
    <div class="row-actions"><div class="seg" id="days-seg"><button data-days="7" class="${state.filter.days === 7 ? 'on' : ''}">7 d</button><button data-days="30" class="${state.filter.days === 30 ? 'on' : ''}">30 d</button><button data-days="0" class="${!state.filter.days ? 'on' : ''}">Todo</button></div>
    <button class="btn" id="export-top">Exportar</button></div></div>
    <div class="layout"><div class="stack">${latestCard}
      <div class="card"><div class="card-head"><h2>Últimas misiones</h2><span class="meta">${state.missions.length} visibles</span></div>${historyTable(state.missions)}</div>
    </div>${right}</div>`;
  applyBars(view);
  $$('#days-seg button').forEach((b) => b.onclick = () => { state.filter.days = Number(b.dataset.days) || 0; loadList(); });
  $$('[data-mission]', view).forEach((row) => row.onclick = () => { location.hash = '#/vuelo/' + encodeURIComponent(row.dataset.mission); });
  $('#export-top').onclick = () => exportMission(latest && latest.id);
}
async function exportMission(id) {
  if (!id) { toast('No hay misiones para exportar'); return; }
  try {
    const d = await fetchDetail(id); const files = d.files_data || [];
    const wanted = files.filter((f) => f.kind === 'pdf' || f.kind === 'geojson');
    if (!wanted.length) { toast('Esta misión no tiene PDF ni GeoJSON; usa Exportar en la app.'); return; }
    for (const f of wanted) { const a = document.createElement('a'); a.href = `/api/file/${encodeURIComponent(id)}/${f.kind}`; a.download = f.name; document.body.appendChild(a); a.click(); a.remove(); }
  } catch (e) { toast('No se pudo exportar'); }
}
async function exportDetail() {
  if (!state.detail) return;
  const id = state.detail.id, wanted = (state.detail.files_data || []).filter((f) => f.kind === 'pdf' || f.kind === 'geojson');
  if (!wanted.length) { toast('Esta misión no tiene PDF ni GeoJSON; usa Exportar en la app.'); return; }
  for (const f of wanted) { const a = document.createElement('a'); a.href = `/api/file/${encodeURIComponent(id)}/${f.kind}`; a.download = f.name; document.body.appendChild(a); a.click(); a.remove(); }
}

function defaultCursor(d) {
  if (Number.isFinite(d.peak_age_s) && Number.isFinite(d.peak_age_ms) && d.peak_age_ms > 0) return d.peak_age_s;
  return 0;
}
function chartPoint(detail, key, t) {
  const data = series(detail, key); if (!data.length) return null;
  const dur = Math.max(detail.duration_s || 0, 1), w = 400, h = 140, padL = 8, padR = 8, padT = 10, padB = 16;
  const vals = data.map((d) => d[1]), [min, max] = niceExtent(vals);
  const x = padL + (Math.max(0, Math.min(dur, t)) / dur) * (w - padL - padR);
  const s = sampleAt(detail, t); const v = s && s[key] !== undefined ? s[key] : null;
  const y = v === null ? null : padT + (1 - (v - min) / (max - min)) * (h - padT - padB);
  return { x, y };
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
  ['alt', 'batt', 'age'].forEach((key) => {
    const pt = chartPoint(d, key, t); if (!pt) return;
    $$(`.chart-cursor[data-key="${key}"]`).forEach((line) => { line.setAttribute('x1', pt.x.toFixed(1)); line.setAttribute('x2', pt.x.toFixed(1)); });
    $$(`.chart-dot[data-key="${key}"]`).forEach((dot) => {
      if (pt.y === null) { dot.style.display = 'none'; return; }
      dot.style.display = ''; dot.setAttribute('cx', pt.x.toFixed(1)); dot.setAttribute('cy', pt.y.toFixed(1));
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
    <div class="metric"><span>Muestras</span><b>${d.samples}</b></div>
  </div>`;
}
function filesHtml(d) {
  const files = d.files_data || [];
  if (!files.length) return '<div class="low">Sin archivos descargables.</div>';
  const label = (f) => f.kind === 'json' ? 'JSON' : f.kind === 'csv' ? 'CSV' : f.kind === 'pdf' ? 'PDF' : f.kind === 'geojson' ? 'GEO' : 'MP4';
  return `<div class="files">${files.map((f) => `<a class="file-row" href="/api/file/${encodeURIComponent(d.id)}/${attr(f.kind)}" download="${attr(f.name)}">
    <span class="ext">${label(f)}</span><span class="fname">${esc(f.name)}</span><span class="fsize">${fmtBytes(f.size)} ↓</span></a>`).join('')}</div>`;
}
function incidentsHtml(d) {
  const list = d.incidents_data || [];
  if (!list.length) return '<div class="low">Despegue, recorrido y aterrizaje sin incidencias.</div>';
  return list.slice(0, 6).map((e) => `<div class="incident-card"><b>${esc(e.label)} · ${clock(e.start_s)}</b><span>${e.start_s === e.end_s ? `Instante ${clock(e.start_s)}.` : `Intervalo ${clock(e.start_s)} – ${clock(e.end_s)}.`}</span></div>`).join('');
}
function sideMissionHtml(d, mode) {
  const inc = (d.incidents_data || []).length;
  const peak = Number.isFinite(d.peak_age_ms) ? `<button class="peak-btn" data-peak="${d.peak_age_s || 0}"><span>Edad máxima de telemetría</span><b>${fmtAge(d.peak_age_ms)} · ${clock(d.peak_age_s || 0)}</b></button>` : '';
  return `<div class="card"><div class="card-head"><h2>Instante seleccionado</h2><span class="meta"><span class="js-time">${clock(state.cursor)}</span> / ${clock(d.duration_s)}</span></div>
    <div class="big-time js-time">${clock(state.cursor)}</div>
    <div class="low mono tiny">t = ${state.cursor.toFixed(3)} s · muestra ${Math.round((sampleAt(d, state.cursor) || {}).t ?? state.cursor)} de ${d.samples}</div>
    <div class="telemetry"><div><span>Altitud</span><b class="js-cur-alt">—</b></div><div><span>Batería</span><b class="js-cur-batt">—</b></div><div><span>Edad telemetría</span><b class="js-cur-age">—</b></div></div>
    <p class="low hint">Mueve el cursor sobre el recorrido o las gráficas. <span class="js-cur-inc"></span></p>
    ${peak}
  </div>
  <div class="card"><div class="card-head"><h2>Incidencias</h2><span class="meta">${inc}</span></div>${incidentsHtml(d)}</div>
  <div class="card"><div class="card-head"><h2>Archivos</h2><span class="meta">${(d.files_data || []).length} elementos</span></div>${filesHtml(d)}</div>`;
}
function missionPageShell(d, mode) {
  const title = mode === 'player' ? 'Reproductor' : mode === 'charts' ? 'Gráficas' : d.title;
  const sub = mode === 'vuelo' ? `${fmtDate(d)} · ${d.source} · ${d.samples} muestras · 1 Hz` : `${d.title} · ${fmtDate(d)} · ${d.samples} muestras`;
  const back = `<a class="link-btn back-link" href="#/">← Volver al historial</a>`;
  return `${back}<div class="row-head"><div><h1>${esc(title)}</h1><p class="sub">${esc(sub)}</p></div>
    <div class="row-actions tight"><button class="btn primary" id="export-detail">Exportar PDF y GeoJSON</button></div></div>
    ${metricsHtml(d)}`;
}
async function renderMission(mode) {
  const hash = location.hash.replace(/^#\/?/, '');
  const parts = hash.split('/'); const requested = parts[1] ? decodeURIComponent(parts[1]) : '';
  if (!state.missions.length) await loadList();
  const id = requested || state.currentId || (state.missions[0] && state.missions[0].id);
  if (!id) { $('#view').innerHTML = '<div class="empty">No hay misiones guardadas todavía.</div>'; return; }
  const d = await fetchDetail(id); state.detail = d; state.currentId = d.id; state.cursor = defaultCursor(d);
  navActive(mode === 'charts' ? 'charts' : mode === 'player' ? 'player' : 'history');
  setCrumb(['Historial', d.title]);
  const view = $('#view');
  const mapCard = `<div class="card"><div class="card-head"><h2>Recorrido</h2><span class="meta">${fmtDist(d.distance_m)} · ${d.samples} muestras · 1 Hz</span></div>
    <div class="map-box tall" id="map-wrap">${mapSvg(d, 'mission-map')}<div class="map-label">${d.has_gps ? 'Recorrido GPS' : 'Sin posición GPS'}</div><div class="map-legend"><span class="legend-route">━ Recorrido</span></div></div></div>`;
  const slider = `<div class="slider-row"><button class="play-btn ghost" id="play-btn" aria-label="Reproducir">${state.playing ? '❚❚' : '▶'}</button><span class="mono low">${clock(0)}</span><input id="cursor-slider" type="range" min="0" max="${Math.max(0.001, d.duration_s || 0)}" step="0.01" value="${state.cursor}"><span class="mono js-time">${clock(state.cursor)}</span><span class="mono low">${clock(d.duration_s)}</span></div>`;
  const charts = `<div class="card"><div class="card-head"><h2>Telemetría</h2><span class="meta">cursor común en <span class="js-time">${clock(state.cursor)}</span></span></div>
    <div class="charts">${chartBlock(d, 'alt', 'Altitud (m)', '#9dd4ff', state.cursor)}${chartBlock(d, 'batt', 'Batería (%)', '#8ed7b4', state.cursor)}${chartBlock(d, 'age', 'Antigüedad de telemetría (ms)', '#ff9288', state.cursor)}</div></div>`;
  let body = '';
  if (mode === 'player') {
    const hasVideo = (d.videos || []).some((v) => v.kind === (state.videoHud ? 'video-hud' : 'video-clean'));
    const kind = state.videoHud ? 'video-hud' : 'video-clean';
    const video = hasVideo ? `<div class="video-wrap"><video id="mission-video" controls playsinline preload="metadata" src="/api/file/${encodeURIComponent(d.id)}/${kind}"></video></div>`
      : `<div class="empty">Sin vídeo asociado a esta misión. Puedes reproducir la telemetría con el botón de play.</div>`;
    const toggles = (d.videos || []).length > 1 ? `<div class="seg mb" id="hud-seg"><button data-hud="0" class="${!state.videoHud ? 'on' : ''}">Limpia</button><button data-hud="1" class="${state.videoHud ? 'on' : ''}">HUD</button></div>` : '';
    body = `<div class="layout"><div class="stack"><div class="card"><div class="card-head"><h2>Reproductor</h2><span class="meta">${esc(d.source)}</span></div>${toggles}${video}</div>
      ${mapCard}${charts}</div><div class="stack">${sideMissionHtml(d, mode)}</div></div>`;
  } else if (mode === 'charts') {
    body = `<div class="layout"><div class="stack"><div class="card"><div class="card-head"><h2>Telemetría</h2><span class="meta">cursor común en <span class="js-time">${clock(state.cursor)}</span></span></div>${slider}
      <div class="charts single">${chartBlock(d, 'alt', 'Altitud (m)', '#9dd4ff', state.cursor, true)}${chartBlock(d, 'batt', 'Batería (%)', '#8ed7b4', state.cursor, true)}${chartBlock(d, 'age', 'Antigüedad de telemetría (ms)', '#ff9288', state.cursor, true)}</div></div></div><div class="stack">${sideMissionHtml(d, mode)}</div></div>`;
  } else {
    body = `<div class="layout"><div class="stack">${mapCard}${slider}${charts}</div><div class="stack">${sideMissionHtml(d, mode)}</div></div>`;
  }
  view.innerHTML = missionPageShell(d, mode === 'player' ? 'player' : mode === 'charts' ? 'charts' : 'vuelo') + body;
  applyBars(view);
  $('#export-detail').onclick = exportDetail;
  bindMission(d, mode);
  updateCursorUi();
}
function bindMission(d, mode) {
  const slider = $('#cursor-slider');
  if (slider) slider.addEventListener('input', () => setCursor(Number(slider.value)));
  const play = $('#play-btn');
  if (play) play.onclick = () => togglePlay(d);
  $$('.chart svg[data-chart]').forEach((svg) => svg.addEventListener('click', (ev) => {
    const rect = svg.getBoundingClientRect(); if (!rect.width) return;
    const frac = Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width));
    setCursor(frac * (d.duration_s || 0));
  }));
  $$('.incident-card, .incident-row').forEach((el) => el.addEventListener('click', () => {
    const m = (el.textContent || '').match(/(\d{1,2}):(\d{2})/); if (m) setCursor(Number(m[1]) * 60 + Number(m[2]));
  }));
  $$('.peak-btn').forEach((b) => b.addEventListener('click', () => setCursor(Number(b.dataset.peak))));
  $$('#hud-seg button').forEach((b) => b.onclick = () => {
    state.videoHud = b.dataset.hud === '1'; const old = state.cursor; renderMission('player').then(() => { setCursor(old); const v = $('#mission-video'); if (v) v.currentTime = old; });
  });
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

async function renderMapPage() {
  navActive('map'); setCrumb(['Historial', 'Mapa']);
  if (!state.missions.length) await loadList();
  let detail = null; const first = state.missions.find((m) => m.has_gps) || state.missions[0];
  if (first) { try { detail = await fetchDetail(first.id); } catch (e) {} }
  const view = $('#view');
  const list = state.missions.slice(0, 8).map((m) => `<div class="incident-row" data-mission="${attr(m.id)}"><div><b>${esc(m.title)}</b><div class="low">${fmtDate(m)} · ${esc(m.source)}</div></div><span class="when">${clock(m.duration_s)}</span></div>`).join('');
  view.innerHTML = `<div class="row-head"><div><h1>Mapa</h1><p class="sub">${detail ? `Último recorrido · ${esc(detail.title)}` : 'Sin recorridos guardados'}</p></div></div>
    <div class="layout"><div class="stack"><div class="card"><div class="card-head"><h2>Mapa de misiones</h2><span class="meta">${detail ? `${fmtDist(detail.distance_m)} · ${detail.has_gps ? 'GPS' : 'sin GPS'}` : ''}</span></div>
      <div class="map-box page">${detail ? mapSvg(detail, 'map-page') : '<div class="empty">Sin datos</div>'}<div class="map-label">${detail ? esc(detail.title) : ''}</div></div></div></div>
      <div class="stack"><div class="card"><div class="card-head"><h2>Misiones</h2><span class="meta">${state.missions.length}</span></div>${list || '<div class="low">Sin misiones</div>'}</div>
      ${detail ? `<div class="card"><div class="card-head"><h2>Resumen del último vuelo</h2></div>${metricsHtml(detail)}</div>` : ''}</div></div>`;
  applyBars(view);
  $$('[data-mission]', view).forEach((row) => row.onclick = () => { location.hash = '#/vuelo/' + encodeURIComponent(row.dataset.mission); });
}

async function route() {
  if (!state.session || !state.session.authenticated) { showLogin(); return; }
  showApp(); sessionCard();
  const hash = location.hash || '#/';
  if (hash.startsWith('#/vuelo/')) { await renderMission('vuelo'); return; }
  if (hash.startsWith('#/reproductor')) { await renderMission('player'); return; }
  if (hash.startsWith('#/graficas')) { await renderMission('charts'); return; }
  if (hash.startsWith('#/mapa')) { await renderMapPage(); return; }
  if (!state.missions.length) { await loadList(); }
  if (!state.missions.length && !state.stored) { navActive('history'); setCrumb(['Historial', 'Resumen']); $('#view').innerHTML = '<div class="card"><h1>Historial de misiones</h1><p class="sub">Todavía no hay vuelos guardados en este equipo. Cuando Cometa guarde una misión aparecerá aquí.</p></div>'; return; }
  await renderHistory();
}

function bindChrome() {
  const search = $('#search');
  if (search) {
    let timer;
    search.addEventListener('input', () => {
      clearTimeout(timer); timer = setTimeout(async () => {
        state.filter.q = search.value;
        if (!location.hash.startsWith('#/') || location.hash !== '#/') location.hash = '#/';
        try { await loadList(); } catch (e) { if (e.message !== 'unauthorized') toast('No se pudo cargar el historial'); }
      }, 220);
    });
  }
  window.addEventListener('hashchange', () => { stopPlay(); route().catch((e) => { if (e.message !== 'unauthorized') toast('Error al abrir la vista'); }); });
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
    state.session = await api('/api/session');
    if (!state.session.authenticated) { showLogin(); return; }
    showApp(); bindChromeOnce();
    await loadList();
    await route();
  } catch (e) { if (e.message !== 'unauthorized') showLogin(); }
}
document.addEventListener('DOMContentLoaded', boot);
