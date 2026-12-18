'use strict';
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
const L = window.L || ((s) => s);
const LOCALE = window.COMETA_I18N ? window.COMETA_I18N.locale : 'es-ES';
const state = {
  session: null, missions: [], totals: {}, sources: [], recent: [], filter: { days: 30, q: '', source: '' },
  stored: 0, filtered: {}, detail: null, currentId: '', details: new Map(), cursor: 0, playing: false, raf: 0,
  videoHud: false, loading: false, chartGeo: null,
  compareId: '', compareDetail: null,
  media: null, galleryFilter: { days: 30, source: '' }, mediaOpen: null, videoVariant: 0,
  cloud: false, providers: [], live: null, liveTimer: 0, sheet: { target: 'history', days: 30, source: '' }, renderGen: 0, mediaAt: 0, focusReturn: null,
  sort: 'newest', pendingCursor: null, confirmAction: null, dialogReturn: null, galleryItems: [], galleryIndex: -1, sessionTimer: 0, keyPrefix: '', keyPrefixAt: 0,
};
let busyCount = 0;
function setBusy(delta) {
  busyCount = Math.max(0, busyCount + delta);
  const el = $('#progress'); if (!el) return;
  el.classList.toggle('hidden', busyCount === 0);
  el.setAttribute('aria-hidden', busyCount ? 'false' : 'true');
}
const initials = (name, email) => {
  const base = String(name || email || '?').trim();
  const parts = base.split(/[\s@._-]+/).filter(Boolean);
  const first = (parts[0] || '?')[0] || '?';
  const second = parts.length > 1 ? (parts[1][0] || '') : '';
  return (first + second).toUpperCase();
};
const esc = (v) => String(v ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const attr = (v) => esc(v);
const clock = (s) => {
  if (!Number.isFinite(s) || s < 0) s = 0;
  const t = Math.round(s), h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), sec = t % 60;
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}` : `${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}`;
};
const fmtDist = (m) => !Number.isFinite(m) ? '—' : m >= 1000 ? `${(m / 1000).toLocaleString(LOCALE, { maximumFractionDigits: 2, minimumFractionDigits: 1 })} km` : `${Math.round(m)} m`;
const fmtAlt = (v) => Number.isFinite(v) ? `${v.toLocaleString(LOCALE, { maximumFractionDigits: 1 })} m` : '—';
const fmtSpeed = (v) => Number.isFinite(v) ? `${v.toLocaleString(LOCALE, { maximumFractionDigits: 1 })} m/s` : '—';
const fmtBatt = (v) => Number.isFinite(v) ? `${Math.round(v)} %` : '—';
const fmtAge = (v) => Number.isFinite(v) ? `${Math.round(v)} ms` : '—';
const fmtBytes = (n) => {
  n = Number(n) || 0;
  if (n >= 1073741824) return `${(n / 1073741824).toLocaleString(LOCALE, { maximumFractionDigits: 2 })} GB`;
  if (n >= 1048576) return `${(n / 1048576).toLocaleString(LOCALE, { maximumFractionDigits: 1 })} MB`;
  if (n >= 1024) return `${Math.round(n / 1024).toLocaleString(LOCALE)} KB`;
  return `${n} B`;
};
const fmtDate = (m) => {
  if (!Number.isFinite(m.start) || m.start < 946684800) return m.date || '—';
  try {
    return new Intl.DateTimeFormat(LOCALE, { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' }).format(new Date(m.start * 1000));
  } catch { return m.date || '—'; }
};
const fmtStamp = (t) => {
  if (!Number.isFinite(t) || t < 946684800) return '—';
  try {
    return new Intl.DateTimeFormat(LOCALE, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(new Date(t * 1000));
  } catch { return '—'; }
};
const fmtDateParts = (m) => {
  if (!Number.isFinite(m.start) || m.start < 946684800) return { day: '--', mon: '', rest: m.date || '' };
  const d = new Date(m.start * 1000);
  return { day: String(d.getDate()).padStart(2, '0'), mon: new Intl.DateTimeFormat(LOCALE, { month: 'short' }).format(d).replace('.', ''), rest: `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}` };
};
let toastTimer;
function toast(message, tone = '') {
  const el = $('#toast'); if (!el) return;
  el.textContent = message; el.classList.remove('hidden', 'ok', 'warn'); if (tone) el.classList.add(tone);
  clearTimeout(toastTimer); toastTimer = setTimeout(() => el.classList.add('hidden'), 3600);
}
async function api(path, options = {}) {
  const opts = { method: options.method || 'GET', credentials: 'same-origin', headers: {} };
  if (options.body !== undefined) { opts.headers['Content-Type'] = 'application/json'; opts.body = JSON.stringify(options.body); }
  const busy = !options.silent && path !== '/api/live';
  if (busy) setBusy(1);
  let res;
  try {
    res = await fetch(path, opts);
  } catch (e) {
    throw new Error(navigator.onLine === false ? L('Sin conexión') : L('Error de red'));
  } finally {
    if (busy) setBusy(-1);
  }
  if (res.status === 401) { showLogin(); throw new Error('unauthorized'); }
  const type = res.headers.get('content-type') || '';
  const data = type.includes('application/json') ? await res.json() : await res.text();
  if (!res.ok) { const err = new Error(typeof data === 'string' ? data : (data.error || `HTTP ${res.status}`)); err.status = res.status; err.data = data; throw err; }
  return data;
}
function applyBrand() {
  $$('.brand-sub').forEach((el) => { el.textContent = state.cloud ? 'Cometapp Cloud' : L('panel local'); });
  document.title = state.cloud ? L('Cometa · Panel en la nube') : L('Cometa · Panel local');
}
function applyLoginArt() {
  const cloud = !!state.cloud;
  const a = $('#art-a'), b = $('#art-b'), lead = $('#art-lead'), steps = $('#art-steps');
  if (!a || !b || !lead || !steps) return;
  if (cloud) {
    a.textContent = L('Tu vuelo sigue');
    b.innerHTML = `<em>${L('en tierra.')}</em>`;
    lead.textContent = L('Una cuenta privada para abrir la bitácora desde cualquier navegador. La nube copia y muestra: no vuela, no graba y no cambia ajustes.');
    steps.innerHTML = `<li><span class="num">01</span><div><b>${L('Entra')}</b><span>${L('Google o GitHub con el mismo correo verificado.')}</span></div></li><li><span class="num">02</span><div><b>${L('Vincula')}</b><span>${L('Código de 8 caracteres desde Ajustes → Sistema → Panel en la nube.')}</span></div></li><li><span class="num">03</span><div><b>${L('Revisa')}</b><span>${L('Historial, vuelo, galería y cabina en vivo. Solo lectura.')}</span></div></li>`;
  } else {
    a.textContent = L('Tu panel,');
    b.innerHTML = `<em>${L('en tu red.')}</em>`;
    lead.textContent = L('Solo lectura, sin cuenta y sin Internet. Empareja este dispositivo con el código que muestra Cometa y consulta tus vuelos desde el móvil o el ordenador.');
    steps.innerHTML = `<li><span class="num">01</span><div><b>${L('Activa')}</b><span>${L('Ajustes → Sistema → Panel web local y elige el alcance.')}</span></div></li><li><span class="num">02</span><div><b>${L('Empareja')}</b><span>${L('Escribe el código de 6 dígitos o escanea el QR.')}</span></div></li><li><span class="num">03</span><div><b>${L('Revisa')}</b><span>${L('Historial, vuelo, galería y cabina en vivo. Solo lectura.')}</span></div></li>`;
  }
}
function showLogin(session) {
  if (session && (session.cloud || session.scope === 'cloud')) state.cloud = true;
  if (session && Array.isArray(session.providers)) state.providers = session.providers;
  state.session = null; state.details.clear(); stopLive(); stopPlay();
  closeModal(); closeFilterSheet(); openDrawer(false);
  document.body.classList.toggle('cloud-mode', state.cloud);
  const login = $('#login'); if (login) login.setAttribute('aria-labelledby', state.cloud ? 'cloud-title' : 'login-title');
  $('#app').classList.add('hidden'); $('#login').classList.remove('hidden');
  const form = $('#login-form'); const cloud = $('#cloud-login');
  if (cloud) cloud.classList.toggle('hidden', !state.cloud);
  if (form) form.classList.toggle('hidden', !!state.cloud);
  applyBrand();
  applyLoginArt();
  if (state.cloud) {
    const next = encodeURIComponent(location.pathname + location.search + location.hash || '/');
    const providers = state.providers;
    const gh = $('#login-github'); if (gh) { gh.classList.toggle('hidden', !providers.includes('github')); gh.href = `/auth/github?next=${next}`; }
    const go = $('#login-google'); if (go) { go.classList.toggle('hidden', !providers.includes('google')); go.href = `/auth/google?next=${next}`; }
    const dev = $('#login-dev'); if (dev) { dev.classList.toggle('hidden', !providers.includes('dev')); dev.href = `/auth/dev?next=${next}`; }
    const err = $('#cloud-error'); if (err) err.textContent = providers.length ? '' : L('El inicio de sesión aún no está disponible.');
    const first = [gh, go, dev].find((el) => el && !el.classList.contains('hidden'));
    if (first) requestAnimationFrame(() => { try { first.focus(); } catch (e) {} });
    return;
  }
  const pair = new URLSearchParams(location.search).get('pair');
  const input = $('#pair-code');
  if (pair && /^[0-9]{6}$/.test(pair) && input) input.value = `${pair.slice(0, 3)} ${pair.slice(3)}`;
  if (input) requestAnimationFrame(() => { try { input.focus(); } catch (e) {} });
}
function openDialog(el, preferred) {
  if (!el) return;
  state.dialogReturn = document.activeElement;
  el.classList.remove('hidden');
  const target = preferred || el.querySelector('button:not([disabled]), a[href], input:not([disabled]), [tabindex]:not([tabindex="-1"])');
  if (target) requestAnimationFrame(() => { try { target.focus(); } catch (e) {} });
}
function closeDialog(el) {
  if (!el) return;
  const wasOpen = !el.classList.contains('hidden');
  el.classList.add('hidden');
  if (el.id === 'confirm-modal') { state.confirmAction = null; const ci = $('#confirm-input'); if (ci) ci.value = ''; }
  if (wasOpen && state.dialogReturn && state.dialogReturn.focus) { try { state.dialogReturn.focus(); } catch (e) {} }
  state.dialogReturn = null;
}
function confirmDialog({ title, message, confirmLabel = L('Confirmar'), danger = true, onConfirm, requireText = '' }) {
  const wrap = $('#confirm-modal'); if (!wrap) return;
  const ok = $('#confirm-ok'), cancel = $('#confirm-cancel');
  const inputWrap = $('#confirm-input-wrap'), input = $('#confirm-input'), label = $('#confirm-label');
  $('#confirm-title').textContent = title;
  $('#confirm-desc').textContent = message;
  ok.textContent = confirmLabel;
  ok.classList.toggle('danger', !!danger);
  ok.classList.toggle('primary', !danger);
  const need = requireText ? String(requireText).trim().toUpperCase() : '';
  if (inputWrap && input && label) {
    inputWrap.classList.toggle('hidden', !need);
    if (need) { label.textContent = L('Escribe {need} para confirmar', { need }); input.placeholder = need; input.value = ''; }
    input.oninput = () => { ok.disabled = !!need && input.value.trim().toUpperCase() !== need; };
  }
  ok.disabled = !!need; cancel.disabled = false;
  state.confirmAction = onConfirm;
  openDialog(wrap, need ? input : cancel);
  ok.onclick = async () => {
    if (!state.confirmAction || ok.disabled) return;
    ok.disabled = true; cancel.disabled = true;
    try {
      await state.confirmAction();
      closeDialog(wrap);
    } catch (e) {
      if (e.message !== 'unauthorized') toast(navigator.onLine === false ? L('Sin conexión') : L('No se pudo completar la operación'), 'warn');
    } finally {
      ok.disabled = false; cancel.disabled = false;
    }
  };
  cancel.onclick = () => closeDialog(wrap);
}
function logoutNow() {
  api('/api/logout', { method: 'POST', body: {} }).then(() => location.reload()).catch(() => toast(L('No se pudo desconectar'), 'warn'));
}
function deleteAccountNow() {
  confirmDialog({
    title: L('Eliminar cuenta'),
    message: L('Se borrarán tu cuenta, tus identidades, dispositivos, sesiones y todos los vuelos sincronizados en la nube. Esta acción no se puede deshacer. La copia local y el panel local no se tocan.'),
    confirmLabel: L('Eliminar cuenta'),
    danger: true,
    requireText: L('ELIMINAR'),
    onConfirm: async () => { await api('/api/account', { method: 'DELETE', body: {} }); location.reload(); },
  });
}
function openShortcuts() { openDialog($('#shortcuts-modal'), $('#shortcuts-close')); }
function closeShortcuts() { closeDialog($('#shortcuts-modal')); }
function filterChips(target) {
  const f = target === 'gallery' ? state.galleryFilter : state.filter;
  const chips = [];
  if (f.days) chips.push(`<button type="button" class="chip-filter" data-fclear="days"><b>${L('Últimos {n} días', { n: f.days })}</b> ×</button>`);
  if (f.source) chips.push(`<button type="button" class="chip-filter" data-fclear="source"><b>${esc(f.source)}</b> ×</button>`);
  if (target !== 'gallery' && state.filter.q.trim()) chips.push(`<button type="button" class="chip-filter" data-fclear="q"><b>“${esc(state.filter.q.trim())}”</b> ×</button>`);
  return chips.length ? `<div class="filter-chips">${chips.join('')}</div>` : '';
}
function bindFilterChips(root, target, retry) {
  $$('[data-fclear]', root).forEach((b) => b.onclick = () => {
    const what = b.dataset.fclear;
    const f = target === 'gallery' ? state.galleryFilter : state.filter;
    if (what === 'q') {
      state.filter.q = '';
      const s = $('#search'); if (s) s.value = '';
      updateSearchClear();
    } else if (what === 'days') f.days = 0;
    else if (what === 'source') f.source = '';
    if (target === 'gallery') renderGallery();
    else if (typeof retry === 'function') retry();
    else loadList().then(renderHistoryIfHere).catch(() => toast(L('No se pudo filtrar'), 'warn'));
  });
}
function updateSearchClear() {
  const s = $('#search'), c = $('#search-clear'), k = $('.search-kbd');
  if (!s || !c) return;
  const has = !!s.value;
  c.classList.toggle('hidden', !has);
  if (k) k.classList.toggle('hidden', has);
}
function sortedMissions() {
  const arr = state.missions.slice();
  switch (state.sort) {
    case 'duration': arr.sort((a, b) => (b.duration_s || 0) - (a.duration_s || 0)); break;
    case 'distance': arr.sort((a, b) => (b.distance_m || 0) - (a.distance_m || 0)); break;
    case 'altitude': arr.sort((a, b) => (b.max_alt_m || 0) - (a.max_alt_m || 0)); break;
    case 'battery': arr.sort((a, b) => (Number.isFinite(a.min_battery) ? a.min_battery : Infinity) - (Number.isFinite(b.min_battery) ? b.min_battery : Infinity)); break;
    default: break;
  }
  return arr;
}
function dailyActivity(days = 14) {
  const now = new Date();
  const buckets = [];
  for (let i = days - 1; i >= 0; i--) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i);
    buckets.push({ date: d, key: `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`, count: 0 });
  }
  const byKey = new Map(buckets.map((b) => [b.key, b]));
  for (const m of state.missions) {
    if (!Number.isFinite(m.start) || m.start < 946684800) continue;
    const d = new Date(m.start * 1000);
    const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    const b = byKey.get(key); if (b) b.count += 1;
  }
  const max = buckets.reduce((acc, b) => Math.max(acc, b.count), 0);
  return { buckets, max };
}
function dateShort(d) {
  try { return new Intl.DateTimeFormat(LOCALE, { day: 'numeric', month: 'short' }).format(d).replace('.', ''); } catch (e) { return ''; }
}
function showApp() { applyBrand(); $('#login').classList.add('hidden'); $('#app').classList.remove('hidden'); }
function sessionCard() {
  const s = state.session || {}; const local = !!s.local; const cloud = !!s.cloud;
  const host = location.host || '127.0.0.1';
  const user = s.user || {};
  const account = user.email || user.name || s.device || '';
  const top = $('#device-card');
  if (top) {
    if (cloud) {
      const q = s.quota;
      let quota = '';
      if (q && Number(q.limit) > 0) {
        const used = Number(q.used) || 0, limit = Number(q.limit) || 0;
        const pct = Math.max(0, Math.min(100, Math.round(used / limit * 100)));
        const pctLabel = used > 0 && pct === 0 ? '<1' : String(pct);
        quota = `<div class="quota ${pct >= 90 ? 'warn' : ''}"><div class="quota-bar"><i data-w="${pct || (used > 0 ? 1 : 0)}"></i></div><span>${L('{used} de {limit} · {pct} %', { used: fmtBytes(used), limit: fmtBytes(limit), pct: pctLabel })}</span></div>`;
      }
      top.innerHTML = `<div class="account-head"><span class="avatar" aria-hidden="true">${esc(initials(user.name, user.email))}</span><div><b>${L('Tu cuenta')}</b><span class="scope">${esc(account)}</span></div></div>${quota}<a class="link-btn account-link" href="#/cuenta">${L('Ver cuenta →')}</a>`;
    } else {
      top.innerHTML = `<b>${L('Este equipo')}</b><span class="scope">${esc(host)}</span><a class="link-btn account-link" href="#/cuenta">${L('Ver cuenta →')}</a>`;
    }
    applyBars(top);
  }
  const el = $('#session-card'); if (!el) return;
  if (local) {
    el.innerHTML = `<b>${L('Sesión local')}</b><span class="low">${L('Solo lectura')}</span>`;
    return;
  }
  const name = cloud ? (user.name || user.email || L('Cuenta en la nube')) : (s.device || L('Dispositivo de la red'));
  const sub = cloud ? (user.email && user.name ? user.email : L('Cuenta en la nube')) : L('Sesión emparejada');
  el.innerHTML = `<b>${esc(name)}</b><span class="low">${esc(sub)}</span><div class="session-actions"><button class="link-btn" id="logout-btn" type="button">${cloud ? L('Cerrar sesión') : L('Desconectar')}</button>${cloud ? `<button class="link-btn danger-link" id="delete-account-btn" type="button">${L('Eliminar cuenta')}</button>` : ''}</div>`;
  const b = $('#logout-btn'); if (b) b.onclick = logoutNow;
  const del = $('#delete-account-btn'); if (del) del.onclick = deleteAccountNow;
}
async function refreshSession(silent = true) {
  try {
    const session = await api('/api/session', { silent });
    if (!session.authenticated) { showLogin(session); return; }
    state.session = session;
    state.cloud = !!(session.cloud || session.scope === 'cloud');
    state.providers = Array.isArray(session.providers) ? session.providers : [];
    sessionCard();
  } catch (e) { /* sesión caducada o sin red: el siguiente api() decide */ }
}
function onHistoryRoute() { return location.hash === '#/' || location.hash === '' || location.hash === '#'; }
function renderHistoryIfHere() { if (onHistoryRoute()) return renderHistory(); }
function renderSources() {
  const el = $('#sources'); if (!el) return;
  const active = state.filter.source;
  el.innerHTML = `<div class="nav-group">${L('Fuentes')}</div>` + state.sources.map((s) =>
    `<div class="source-row ${active === s.name ? 'active' : ''}" data-source="${attr(s.name)}"><span>${esc(s.name)}</span><span class="count">${esc(s.count)}</span></div>`).join('');
  $$('.source-row', el).forEach((row) => row.addEventListener('click', () => {
    state.filter.source = state.filter.source === row.dataset.source ? '' : row.dataset.source;
    if (location.hash !== '#/' && location.hash !== '#') { location.hash = '#/'; return; }
    loadList().then(renderHistoryIfHere).catch(() => toast(L('No se pudo filtrar el historial')));
  }));
}
function navActive(key) {
  $$('[data-nav]').forEach((a) => {
    const on = a.dataset.nav === key;
    a.classList.toggle('active', on);
    if (on) a.setAttribute('aria-current', 'page'); else a.removeAttribute('aria-current');
  });
}
function setCrumb(parts) {
  $('#crumb').innerHTML = parts.map((p, i) => i === parts.length - 1 ? `<b>${esc(p)}</b>` : `${esc(p)} <span class="low">/</span>`).join(' ');
}
function updateNetChip() {
  const el = $('#net-chip'); if (!el) return;
  el.textContent = location.host || '127.0.0.1';
  el.classList.toggle('offline', navigator.onLine === false);
}
function setTop(primaryLabel, onClick) {
  const el = $('#top-actions');
  el.innerHTML = (primaryLabel ? `<button class="btn primary" id="top-primary" type="button">${esc(primaryLabel)}</button>` : '') +
    `<span class="chip solo">${L('Solo lectura')}</span><span class="chip net" id="net-chip"></span>`;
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
  const p = projectPoints(detail); if (!p) return `<div class="empty">${L('Sin posición GPS en este vuelo')}</div>`;
  const lines = (detail.route || []).map((line) => line.map(p.proj));
  const paths = lines.filter((l) => l.length > 1).map((l) => `<polyline points="${l.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' ')}" fill="none" stroke="#ff5a2a" stroke-width="2.4" stroke-linejoin="round" stroke-linecap="round" pathLength="1" class="route-line"/>`).join('');
  const start = p.proj(p.pts[0]), end = p.proj(p.pts[p.pts.length - 1]);
  const sample = sampleAt(detail, state.cursor);
  const cur = sample && sample.lat !== undefined ? p.proj([sample.lat, sample.lon]) : null;
  const curSvg = cur ? `<g id="${id}-cursor" transform="translate(${cur[0].toFixed(1)} ${cur[1].toFixed(1)})"><circle r="10" fill="none" stroke="#000000" stroke-width="5"/><circle r="10" fill="none" stroke="#9ccbff" stroke-width="2.2"/><circle r="4.5" fill="#f7f6f2"/></g>` : '';
  return `<svg viewBox="0 0 800 400" preserveAspectRatio="xMidYMid meet" role="img" aria-label="${L('Recorrido del vuelo')}">
    <g opacity=".55"><path d="M0 0h800v400H0z" fill="url(#dots)"/></g>
    <defs><pattern id="dots" width="18" height="18" patternUnits="userSpaceOnUse"><circle cx="1.2" cy="1.2" r="1.1" fill="#2a2a2a"/></pattern></defs>
    ${paths}
    <circle cx="${start[0].toFixed(1)}" cy="${start[1].toFixed(1)}" r="5" fill="#8fe3b0" stroke="#000000" stroke-width="2"/>
    <circle cx="${end[0].toFixed(1)}" cy="${end[1].toFixed(1)}" r="4" fill="#c5c3bd" stroke="#000000" stroke-width="2"/>
    <text x="${(start[0] + 9).toFixed(1)}" y="${(start[1] - 7).toFixed(1)}" fill="#c5c3bd" font-family="GeistMono, monospace" font-size="10" paint-order="stroke" stroke="#000000" stroke-width="3">${L('Inicio')}</text>
    <text x="${(end[0] - 9).toFixed(1)}" y="${(end[1] - 8).toFixed(1)}" text-anchor="end" fill="#c5c3bd" font-family="GeistMono, monospace" font-size="10" paint-order="stroke" stroke="#000000" stroke-width="3">${L('Fin')}</text>
    ${curSvg}
  </svg>`;
}
function multiMapSvg(entries, selectedId) {
  if (!entries.length) return `<div class="empty">${L('Todavía no hay recorridos con GPS.')}</div>`;
  const p = projectRoutes(entries.map((e) => e.route));
  if (!p) return `<div class="empty">${L('Todavía no hay recorridos con GPS.')}</div>`;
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
      chunks.push(`<polyline points="${pts}" fill="none" stroke="${isSel ? '#ff5a2a' : '#5a5a5a'}" stroke-width="${isSel ? 2.4 : 1.5}" opacity="${isSel ? 1 : 0.82}" stroke-linejoin="round" stroke-linecap="round" pathLength="1" class="${cls}" data-route-mission="${attr(e.id)}"><title>${esc(e.title)}</title></polyline>`);
    }
  }
  const paths = chunks.join('');
  let dots = '';
  if (selected) {
    const s = selected[0], e = selected[selected.length - 1];
    dots = `<circle cx="${s[0].toFixed(1)}" cy="${s[1].toFixed(1)}" r="5" fill="#8fe3b0" stroke="#000000" stroke-width="2"/><circle cx="${e[0].toFixed(1)}" cy="${e[1].toFixed(1)}" r="4" fill="#c5c3bd" stroke="#000000" stroke-width="2"/>`;
  }
  return `<svg viewBox="0 0 800 400" preserveAspectRatio="xMidYMid meet" role="img" aria-label="${L('Recorridos de las misiones')}">
    <g opacity=".55"><path d="M0 0h800v400H0z" fill="url(#dots)"/></g>
    <defs><pattern id="dots" width="18" height="18" patternUnits="userSpaceOnUse"><circle cx="1.2" cy="1.2" r="1.1" fill="#2a2a2a"/></pattern></defs>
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
  if (!data.length) return `<svg viewBox="0 0 ${CH.w} ${CH.h}" data-chart="${key}"><text x="${CH.w / 2}" y="${CH.h / 2}" fill="#8d8b85" font-size="11" text-anchor="middle">${L('Sin datos')}</text></svg>`;
  const ext = geo.ext[key], dur = geo.dur;
  const grid = [0.25, 0.5, 0.75].map((f) => `<line x1="${CH.padL}" x2="${CH.w - CH.padR}" y1="${(CH.padT + f * (CH.h - CH.padT - CH.padB)).toFixed(1)}" y2="${(CH.padT + f * (CH.h - CH.padT - CH.padB)).toFixed(1)}" stroke="#2e2e2e" stroke-width=".6" opacity=".55"/>`).join('');
  const curX = chartX(cursor, dur).toFixed(1);
  const s = sampleAt(detail, cursor); const cv = s && s[key] !== undefined ? s[key] : null;
  const curY = cv !== null ? chartY(cv, ext).toFixed(1) : null;
  return `<svg viewBox="0 0 ${CH.w} ${CH.h}" preserveAspectRatio="none" data-chart="${key}" role="img" aria-label="${key}">
    ${grid}<path d="${tracePath(data, dur, ext)}" fill="none" stroke="${color}" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/>
    <line class="chart-cursor" data-key="${key}" x1="${curX}" x2="${curX}" y1="${CH.padT}" y2="${CH.h - CH.padB}" stroke="#c5c3bd" stroke-width="1" stroke-dasharray="2 3" opacity=".75"/>
    ${curY !== null ? `<circle class="chart-dot" data-key="${key}" data-series="a" cx="${curX}" cy="${curY}" r="3.6" fill="${color}" stroke="#000000" stroke-width="1.4"/>` : ''}
    <text x="${CH.padL}" y="${CH.h - 4}" fill="#8d8b85" font-size="11">${clock(0)}</text>
    <text x="${CH.w - CH.padR}" y="${CH.h - 4}" fill="#8d8b85" font-size="11" text-anchor="end">${clock(Math.round(dur) === Math.round(detail.duration_s || 0) ? detail.duration_s || 0 : dur)}</text>
  </svg>`;
}
function compareSvg(detail, compare, key, color, cursor) {
  const geo = state.chartGeo || chartGeo(detail, compare);
  const a = series(detail, key), b = series(compare, key);
  if (!a.length && !b.length) return chartSvg(detail, key, color, cursor);
  const ext = geo.ext[key], dur = geo.dur;
  const grid = [0.25, 0.5, 0.75].map((f) => `<line x1="${CH.padL}" x2="${CH.w - CH.padR}" y1="${(CH.padT + f * (CH.h - CH.padT - CH.padB)).toFixed(1)}" y2="${(CH.padT + f * (CH.h - CH.padT - CH.padB)).toFixed(1)}" stroke="#2e2e2e" stroke-width=".6" opacity=".55"/>`).join('');
  const curX = chartX(cursor, dur).toFixed(1);
  const dot = (s, which, fill) => { const v = s && s[key] !== undefined ? s[key] : null; return v === null ? '' : `<circle class="chart-dot" data-key="${key}" data-series="${which}" cx="${curX}" cy="${chartY(v, ext).toFixed(1)}" r="3.6" fill="${fill}" stroke="#000000" stroke-width="1.4"/>`; };
  const endLabel = Math.round(dur) === Math.round(detail.duration_s || 0) ? (detail.duration_s || 0) : dur;
  return `<svg viewBox="0 0 ${CH.w} ${CH.h}" preserveAspectRatio="none" data-chart="${key}" role="img" aria-label="${key}">
    ${grid}
    <path d="${tracePath(a, dur, ext)}" fill="none" stroke="${color}" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/>
    <path d="${tracePath(b, dur, ext)}" fill="none" stroke="#c5c3bd" stroke-width="1.4" stroke-dasharray="4 3" stroke-linejoin="round" stroke-linecap="round"/>
    <line class="chart-cursor" data-key="${key}" x1="${curX}" x2="${curX}" y1="${CH.padT}" y2="${CH.h - CH.padB}" stroke="#c5c3bd" stroke-width="1" stroke-dasharray="2 3" opacity=".75"/>
    ${dot(sampleAt(detail, cursor), 'a', color)}${dot(sampleAt(compare, cursor), 'b', '#c5c3bd')}
    <text x="${CH.padL}" y="${CH.h - 4}" fill="#8d8b85" font-size="11">${clock(0)}</text>
    <text x="${CH.w - CH.padR}" y="${CH.h - 4}" fill="#8d8b85" font-size="11" text-anchor="end">${clock(endLabel)}</text>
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
    const sub = max === null ? '' : key === 'batt' ? L('mín. {v}', { v: val(min) }) : L('máx. {v}', { v: val(max) });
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
  let sub = ''; if (max !== null) sub = key === 'batt' ? L('mín. {v}', { v: val(min) }) : L('máx. {v}', { v: val(max) });
  return `<div class="chart ${big ? 'big' : ''}" data-chart-block="${key}">
    <header><strong>${title}</strong><span>${sub}</span></header>
    <div class="chart-val"><b>${val(cur)}</b></div>
    ${chartSvg(detail, key, color, cursor)}
  </div>`;
}
function batteryClass(v) { return !Number.isFinite(v) ? '' : v < 25 ? 'low' : v < 50 ? 'mid' : 'high'; }
function historyTable(missions) {
  if (!missions.length) {
    const hasFilters = !!(state.filter.days || state.filter.source || state.filter.q.trim());
    return `<div class="empty">${L('No hay misiones para este filtro.')}${hasFilters ? `<br><br><button class="btn" type="button" id="clear-history-filters">${L('Limpiar filtros')}</button>` : ''}</div>`;
  }
  const table = `<table class="table"><thead><tr><th>${L('Fecha')}</th><th>${L('Misión')}</th><th class="hide-m">${L('Fuente')}</th><th>${L('Duración')}</th><th>${L('Recorrido')}</th><th class="hide-m">${L('Altitud máx.')}</th><th>${L('Batería')}</th><th>${L('Incid.')}</th></tr></thead><tbody>` +
    missions.map((m) => {
      const d = fmtDateParts(m);
      const batt = Number.isFinite(m.min_battery) ? `<span class="battery ${batteryClass(m.min_battery)}"><i><b data-w="${Math.max(0, Math.min(100, m.min_battery))}"></b></i>${Math.round(m.min_battery)} %</span>` : '—';
      const inc = Number(m.incidents) > 0 ? `<span class="inc" title="${esc(L('{n} incidencias', { n: Number(m.incidents) }))}">${esc(Number(m.incidents))}</span>` : `<span class="inc zero">—</span>`;
      return `<tr data-mission="${attr(m.id)}" tabindex="0" role="link" aria-label="${attr(m.title)}"><td class="date">${esc(d.day)} ${esc(d.mon)} ${esc(d.rest)}</td><td class="name">${esc(m.title)}</td><td class="hide-m">${esc(m.source)}</td><td class="mono">${clock(m.duration_s)}</td><td>${fmtDist(m.distance_m)}</td><td class="hide-m">${fmtAlt(m.max_alt_m)}</td><td>${batt}</td><td>${inc}</td></tr>`;
    }).join('') + '</tbody></table>';
  const list = `<div class="mission-list">` + missions.map((m) => {
    const d = fmtDateParts(m);
    const batt = Number.isFinite(m.min_battery) ? `${Math.round(m.min_battery)} %` : '—';
    const inc = Number(m.incidents) > 0 ? `<span class="inc">${esc(Number(m.incidents))}</span>` : '<span class="inc zero">—</span>';
    return `<div class="mission-row" data-mission="${attr(m.id)}" tabindex="0" role="link" aria-label="${attr(m.title)}"><div class="mdate"><b>${esc(d.day)}</b><span>${esc(d.mon)}</span></div><div class="mbody"><b>${esc(m.title)}</b><span>${clock(m.duration_s)} · ${fmtDist(m.distance_m)} · ${batt}</span></div>${inc}</div>`;
  }).join('') + '</div>';
  return `<div class="table-wrap">${table}</div>${list}`;
}
function exportMission(id) {
  if (!id) { toast(L('No hay misiones para exportar')); return; }
  fetchDetail(id).then((d) => {
    const wanted = (d.files_data || []).filter((f) => f.kind === 'pdf' || f.kind === 'geojson');
    if (!wanted.length) { toast(L('Esta misión no tiene PDF ni GeoJSON; usa Exportar en la app.')); return; }
    for (const f of wanted) { const a = document.createElement('a'); a.href = `/api/file/${encodeURIComponent(id)}/${f.kind}`; a.download = f.name; document.body.appendChild(a); a.click(); a.remove(); }
  }).catch(() => toast(L('No se pudo exportar')));
}
function exportDetail() {
  if (!state.detail) return;
  const id = state.detail.id, wanted = (state.detail.files_data || []).filter((f) => f.kind === 'pdf' || f.kind === 'geojson');
  if (!wanted.length) { toast(L('Esta misión no tiene PDF ni GeoJSON; usa Exportar en la app.')); return; }
  for (const f of wanted) { const a = document.createElement('a'); a.href = `/api/file/${encodeURIComponent(id)}/${f.kind}`; a.download = f.name; document.body.appendChild(a); a.click(); a.remove(); }
}
function daysSeg(id, current) {
  return `<div class="seg days-desktop" id="${id}" role="group" aria-label="${L('Rango')}"><button type="button" data-days="7" aria-pressed="${current === 7}" class="${current === 7 ? 'on' : ''}">7 d</button><button type="button" data-days="30" aria-pressed="${current === 30}" class="${current === 30 ? 'on' : ''}">30 d</button><button type="button" data-days="0" aria-pressed="${!current}" class="${!current ? 'on' : ''}">${L('Todo')}</button></div>`;
}
async function renderHistory() {
  const gen = ++state.renderGen;
  navActive('history'); setCrumb([L('Historial'), L('Misiones')]);
  stopPlay();
  const latest = state.missions.find((m) => m.has_gps) || state.missions[0] || null;
  setTop(latest ? L('Exportar') : null, () => exportMission(latest && latest.id));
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
  const missions = sortedMissions();
  const sel = entries.find((e) => e.id === (latest && latest.id)) || entries[0];
  const mapCard = `<div class="card"><div class="card-head"><h2>${L('Mapa de misiones')}</h2><span class="meta">${state.filter.days ? L('últimos {n} días', { n: state.filter.days }) : L('todo')} · ${L('{n} recorridos', { n: entries.length })}</span></div>
    <div class="map-box">${multiMapSvg(entries, sel && sel.id)}<div class="map-label">${entryCount(entries)}</div><div class="map-legend"><span class="legend-route">━ ${esc(sel ? sel.title : L('Recorrido'))}</span><span class="low">${L('━ Otros recorridos')}</span></div></div></div>`;
  const act = dailyActivity(14);
  const actTotal = act.buckets.reduce((a, b) => a + b.count, 0);
  const bars = act.buckets.map((b) => `<i class="${b.count ? '' : 'is-empty'}" data-h="${act.max ? Math.max(6, Math.round(b.count / act.max * 100)) : 6}" title="${esc(dateShort(b.date))}: ${b.count} ${b.count === 1 ? L('misión') : L('misiones')}"></i>`).join('');
  const axis = `<div class="activity-axis"><span>${esc(dateShort(act.buckets[0].date))}</span><span>${esc(dateShort(act.buckets[act.buckets.length - 1].date))}</span></div>`;
  const batt = missions.filter((m) => Number.isFinite(m.min_battery)).slice(0, 8).slice().reverse();
  const battMin = batt.length ? Math.min(...batt.map((m) => m.min_battery)) : null;
  const battAvg = batt.length ? batt.reduce((a, m) => a + m.min_battery, 0) / batt.length : null;
  const battCard = batt.length ? `<div class="card"><div class="card-head"><h2>${L('Batería mínima')}</h2><span class="meta">${L('{n} misiones', { n: batt.length })}</span></div>
    <div class="kpi"><b>${Math.round(battMin)} %</b><span>${L('media {pct} %', { pct: Math.round(battAvg) })}</span></div>
    <div class="activity">${batt.map((m) => `<i class="batt-${batteryClass(m.min_battery)}" data-h="${Math.max(4, Math.min(100, m.min_battery))}" title="${attr(m.title)}: ${Math.round(m.min_battery)} %"></i>`).join('')}</div></div>` : '';
  const right = `<div class="stack">
    <div class="card live-card hidden" id="live-card"></div>
    <div class="card"><div class="card-head"><h2>${L('Resumen')}</h2><span class="meta">${state.filter.days ? L('últimos {n} días', { n: state.filter.days }) : L('todo')}</span></div>
      <div class="kpis"><div class="kpi"><b>${f.missions || 0}</b><span>${L('misiones')}</span></div><div class="kpi"><b>${filterDur}</b><span>${L('en el aire')}</span></div><div class="kpi"><b>${filterDist}</b><span>${L('recorridos')}</span></div><div class="kpi"><b>${state.sources.length}</b><span>${L('fuentes')}</span></div></div></div>
    <div class="card"><div class="card-head"><h2>${L('Actividad')}</h2><span class="meta">${L('{n} en 14 días', { n: actTotal })}</span></div>
      <div class="activity-wrap"><div class="activity">${bars}</div>${axis}</div></div>
    <div class="card"><div class="card-head"><h2>${L('Incidencias recientes')}</h2><span class="meta">${state.recent.length}</span></div>
      ${state.recent.length ? state.recent.map((r) => `<div class="incident-row" data-mission="${attr(r.mission_id)}" data-start="${esc(Number(r.start_s) || 0)}" tabindex="0" role="link"><div><div class="text-red">${esc(r.label)}</div><div class="low">${esc(r.mission)}</div></div><span class="when">${clock(r.start_s)}</span></div>`).join('') : `<div class="low">${L('Sin incidencias registradas.')}</div>`}</div>
    ${battCard}
  </div>`;
  const sortSelect = `<select id="sort-select" class="sort-select" aria-label="${L('Ordenar misiones')}">
    <option value="newest"${state.sort === 'newest' ? ' selected' : ''}>${L('Más recientes')}</option>
    <option value="duration"${state.sort === 'duration' ? ' selected' : ''}>${L('Más duraderas')}</option>
    <option value="distance"${state.sort === 'distance' ? ' selected' : ''}>${L('Más distancia')}</option>
    <option value="altitude"${state.sort === 'altitude' ? ' selected' : ''}>${L('Más altitud')}</option>
    <option value="battery"${state.sort === 'battery' ? ' selected' : ''}>${L('Menor batería')}</option>
  </select>`;
  view.innerHTML = `<div class="row-head"><div><h1>${L('Historial de vuelo')}</h1><p class="sub">${L('{n} misiones guardadas · {dur} en el aire · {dist} recorridos', { n: t.missions || 0, dur: totalDur, dist: totalDist })}</p></div>
    <div class="row-actions">${daysSeg('days-seg', state.filter.days)}${sortSelect}<button class="btn filters-mobile" id="open-filters" type="button">${L('Filtros')}</button></div></div>
    ${filterChips('history')}
    <div class="layout"><div class="stack">${mapCard}
      <div class="card"><div class="card-head"><h2>${L('Últimas misiones')}</h2><span class="meta">${L('{n} visibles', { n: missions.length })}</span></div>${historyTable(missions)}</div>
    </div>${right}</div>`;
  applyBars(view);
  bindFilterChips(view, 'history');
  const clearBtn = $('#clear-history-filters');
  if (clearBtn) clearBtn.onclick = () => { state.filter = { days: 0, q: '', source: '' }; const s = $('#search'); if (s) s.value = ''; updateSearchClear(); loadList().then(renderHistoryIfHere).catch(() => toast(L('No se pudo filtrar'), 'warn')); };
  const sortEl = $('#sort-select'); if (sortEl) sortEl.onchange = () => { state.sort = sortEl.value; renderHistory().catch(() => toast(L('No se pudo ordenar'), 'warn')); };
  $$('#days-seg button').forEach((b) => b.onclick = () => { state.filter.days = Number(b.dataset.days) || 0; loadList().then(renderHistoryIfHere).catch(() => toast(L('No se pudo filtrar'), 'warn')); });
  const fb = $('#open-filters'); if (fb) fb.onclick = () => openFilterSheet('history');
  const goMission = (id, start) => { if (start !== undefined && Number.isFinite(start)) state.pendingCursor = start; location.hash = '#/vuelo/' + encodeURIComponent(id); };
  $$('[data-mission]', view).forEach((row) => {
    const open = () => goMission(row.dataset.mission, row.dataset.start !== undefined ? Number(row.dataset.start) : undefined);
    row.onclick = open;
    row.onkeydown = (ev) => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); open(); } };
  });
  $$('.map-route', view).forEach((el) => el.addEventListener('click', () => goMission(el.dataset.routeMission)));
  startLive();
}
function entryCount(entries) { return entries.length === 1 ? L('{n} recorrido', { n: entries.length }) : L('{n} recorridos', { n: entries.length }); }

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
  setText('.js-cur-inc', inc ? inc.label : L('Sin incidencia en este instante'));
  const tip = $('#map-tip');
  if (tip) {
    if (s.lat !== undefined && s.lon !== undefined) {
      tip.textContent = `${Number(s.lat).toFixed(5)}, ${Number(s.lon).toFixed(5)} · ${fmtAlt(s.alt)}`;
      tip.classList.remove('hidden');
    } else tip.classList.add('hidden');
  }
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
    <div class="metric"><span>${L('Duración')}</span><b>${clock(d.duration_s)}</b></div>
    <div class="metric"><span>${L('Recorrido')}</span><b>${fmtDist(d.distance_m)}</b></div>
    <div class="metric"><span>${L('Altitud máx.')}</span><b>${fmtAlt(d.max_alt_m)}</b></div>
    <div class="metric"><span>${L('Vel. máx.')}</span><b>${fmtSpeed(d.max_speed_ms)}</b></div>
    <div class="metric"><span>${L('Batería mín.')}</span><b>${fmtBatt(d.min_battery)}</b></div>
    <div class="metric"><span>${L('Muestras')}</span><b>${esc(Number(d.samples) || 0)}</b></div>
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
    rows.push(`<div class="file-row pending"><span class="ext">MP4</span><span class="fname">vuelo-${esc(d.id)}.mp4</span><span class="fsize">${L('no generado · se genera en la app')}</span></div>`);
    note = `<p class="file-note">${L('El MP4 se genera en la app después del vuelo.')}</p>`;
  }
  if (!rows.length) return `<div class="low">${L('Sin archivos descargables.')}</div>`;
  return `<div class="files">${rows.join('')}</div>${note}`;
}
function storyHtml(d) {
  const dur = Math.max(0, Number(d.duration_s) || 0);
  const items = [{ t: 0, label: L('Despegue'), note: L('Inicio de la misión'), cls: '' }];
  for (const e of (d.incidents_data || []).slice(0, 5)) {
    items.push({ t: Number(e.start_s) || 0, label: e.label, note: e.start_s === e.end_s ? L('Instante {time}', { time: clock(e.start_s) }) : `${clock(e.start_s)} – ${clock(e.end_s)}`, cls: 'warn' });
  }
  items.push({ t: dur, label: L('Aterrizaje'), note: L('Fin · {time}', { time: clock(dur) }), cls: '' });
  items.sort((a, b) => a.t - b.t);
  return `<div class="story">${items.map((it) => `<button type="button" class="story-item ${it.cls}" data-start="${esc(it.t)}"><span class="story-time">${clock(it.t)}</span><span class="story-label">${esc(it.label)}</span><span class="story-note">${esc(it.note)}</span></button>`).join('')}</div>`;
}
function sideMissionHtml(d) {
  const inc = (d.incidents_data || []).length;
  const peak = Number.isFinite(d.peak_age_ms) ? `<button class="peak-btn" data-peak="${esc(Number(d.peak_age_s) || 0)}"><span>${L('Edad máxima de telemetría')}</span><b>${fmtAge(d.peak_age_ms)} · ${clock(d.peak_age_s || 0)}</b></button>` : '';
  return `<div class="card"><div class="card-head"><h2>${L('Instante seleccionado')}</h2><span class="meta"><span class="js-time">${clock(state.cursor)}</span> / ${clock(d.duration_s)}</span></div>
    <div class="big-time js-time">${clock(state.cursor)}</div>
    <div class="low mono tiny">t = ${state.cursor.toFixed(3)} s · ${L('{n} muestras · 1 Hz', { n: Number(d.samples) || 0 })}</div>
    <div class="telemetry"><div><span>${L('Altitud')}</span><b class="js-cur-alt">—</b></div><div><span>${L('Batería')}</span><b class="js-cur-batt">—</b></div><div><span>${L('Edad telemetría')}</span><b class="js-cur-age">—</b></div></div>
    <p class="low hint">${L('Mueve el cursor sobre el recorrido o las gráficas.')} <span class="js-cur-inc"></span></p>
    ${peak}
  </div>
  <div class="card"><div class="card-head"><h2>${L('Historia del vuelo')}</h2><span class="meta">${L('{n} eventos', { n: inc + 2 })}</span></div>${storyHtml(d)}</div>
  <div class="card"><div class="card-head"><h2>${L('Archivos')}</h2><span class="meta">${L('{n} elementos', { n: (d.files_data || []).length })}</span></div>${filesHtml(d)}</div>`;
}
async function renderMission() {
  const gen = ++state.renderGen;
  const hash = location.hash.replace(/^#\/?/, '');
  const parts = hash.split('/'); const requested = parts[1] ? decodeURIComponent(parts[1]) : '';
  if (!state.missions.length) await loadList();
  if (gen !== state.renderGen) return;
  const fallback = state.missions.find((m) => m.has_gps) || state.missions[0];
  const id = requested || state.currentId || (fallback && fallback.id);
  if (!id) { $('#view').innerHTML = `<div class="empty">${L('No hay misiones guardadas todavía.')}</div>`; return; }
  let d;
  try { d = await fetchDetail(id); } catch (e) {
    if (e.message === 'unauthorized') return;
    const view = $('#view');
    view.innerHTML = `<a class="link-btn back-link" href="#/">${L('← Volver al historial')}</a><div class="error-card"><h2>${L('No se pudo cargar la misión')}</h2><p class="sub">${esc(e.message === L('Sin conexión') ? L('No hay conexión con el panel.') : L('Comprueba la conexión e inténtalo de nuevo.'))}</p><button class="btn" id="retry-mission" type="button">${L('Reintentar')}</button></div>`;
    const retry = $('#retry-mission'); if (retry) retry.onclick = () => { state.details.delete(id); renderMission().catch(() => {}); };
    return;
  }
  if (gen !== state.renderGen) return;
  const changed = state.currentId !== d.id || !state.detail || state.detail.id !== d.id;
  state.detail = d; state.currentId = d.id;
  if (state.pendingCursor !== null) {
    state.cursor = Math.max(0, Math.min(Number(d.duration_s) || 0, Number(state.pendingCursor) || 0));
    state.pendingCursor = null;
    state.compareId = ''; state.compareDetail = null; state.playing = false;
  } else if (changed) { state.cursor = defaultCursor(d); state.compareId = ''; state.compareDetail = null; }
  if (state.compareId && (!state.compareDetail || state.compareDetail.id === d.id)) {
    if (state.compareId === d.id) { state.compareId = ''; state.compareDetail = null; }
    else { try { state.compareDetail = await fetchDetail(state.compareId); } catch (e) { state.compareId = ''; state.compareDetail = null; } }
  }
  if (gen !== state.renderGen) return;
  const cmp = state.compareId && state.compareDetail && state.compareDetail.id !== d.id ? state.compareDetail : null;
  if (!cmp) { state.compareId = ''; state.compareDetail = null; }
  state.chartGeo = chartGeo(d, cmp);
  navActive('flight'); setCrumb([L('Historial'), d.title]); setTop(L('Exportar PDF y GeoJSON'), exportDetail);
  stopLive();
  const view = $('#view');
  const videos = d.videos || [];
  const hasClean = videos.some((v) => v.kind === 'video-clean');
  const hasHud = videos.some((v) => v.kind === 'video-hud');
  const kind = (!state.videoHud || !hasHud) && hasClean ? 'video-clean' : (hasHud ? 'video-hud' : 'video-clean');
  const videoCard = (hasClean || hasHud) ? `<div class="card"><div class="card-head"><h2>${L('Vídeo')}</h2><span class="meta">${esc(d.source)}</span></div>
    ${(hasClean && hasHud) ? `<div class="seg mb" id="hud-seg" role="group" aria-label="${L('Versión del vídeo')}"><button type="button" data-hud="0" aria-pressed="${!state.videoHud}" class="${!state.videoHud ? 'on' : ''}">${L('Limpia')}</button><button type="button" data-hud="1" aria-pressed="${state.videoHud}" class="${state.videoHud ? 'on' : ''}">HUD</button></div>` : ''}
    <div class="video-wrap"><video id="mission-video" controls playsinline preload="metadata" src="/api/file/${encodeURIComponent(d.id)}/${kind}"></video></div></div>` : '';
  const mapCard = `<div class="card"><div class="card-head"><h2>${L('Recorrido')}</h2><span class="meta">${fmtDist(d.distance_m)} · ${L('{n} muestras · 1 Hz', { n: Number(d.samples) || 0 })}</span></div>
    <div class="map-box tall" id="map-wrap">${mapSvg(d, 'mission-map')}<div class="map-tip hidden" id="map-tip"></div><div class="map-label">${d.has_gps ? L('Recorrido GPS') : L('Sin posición GPS')}</div><div class="map-legend"><span class="legend-route">━ ${L('Recorrido')}</span></div></div></div>`;
  const slider = `<div class="slider-row"><button class="play-btn ghost" id="play-btn" type="button" aria-label="${L('Reproducir')}">${state.playing ? '❚❚' : '▶'}</button><span class="mono low">${clock(0)}</span><input id="cursor-slider" type="range" min="0" max="${Math.max(0.001, d.duration_s || 0)}" step="0.01" value="${state.cursor}"><span class="mono js-time">${clock(state.cursor)}</span><span class="mono low">${clock(d.duration_s)}</span></div>`;
  const others = state.missions.filter((m) => m.id !== d.id);
  const compareSel = `<div class="compare-bar"><label for="compare-select">${L('Comparar')}</label><select id="compare-select" aria-label="${L('Comparar con otra misión')}"><option value="">${L('Ninguna misión')}</option>${others.map((m) => `<option value="${attr(m.id)}" ${state.compareId === m.id ? 'selected' : ''}>${esc(m.title)} · ${esc(fmtStamp(m.start))}</option>`).join('')}</select>${cmp ? `<span class="low mono tiny">${esc(d.title)} vs ${esc(cmp.title)}</span>` : ''}</div>`;
  const charts = `<div class="card"><div class="card-head"><h2>${L('Telemetría')}</h2><span class="meta">${L('cursor común en ')}<span class="js-time">${clock(state.cursor)}</span></span></div>
    ${compareSel}
    <div class="charts">${chartBlock(d, 'alt', L('Altitud (m)'), '#9ccbff', state.cursor, false, cmp)}${chartBlock(d, 'batt', L('Batería (%)'), '#8fe3b0', state.cursor, false, cmp)}${chartBlock(d, 'age', L('Antigüedad de telemetría (ms)'), '#ff7d70', state.cursor)}</div>
    ${cmp ? `<div class="compare-legend"><span><i class="la"></i>${esc(d.title)}</span><span><i class="lb"></i>${esc(cmp.title)}</span></div>` : ''}</div>`;
  const body = `<div class="layout"><div class="stack">${videoCard}${mapCard}${slider}${charts}</div><div class="stack">${sideMissionHtml(d)}</div></div>`;
  const back = `<a class="link-btn back-link" href="#/">${L('← Volver al historial')}</a>`;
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
  $$('.chart svg[data-chart]').forEach((svg) => {
    const seek = (ev) => {
      const rect = svg.getBoundingClientRect(); if (!rect.width) return;
      const frac = Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width));
      setCursor(frac * (state.chartGeo ? state.chartGeo.dur : (d.duration_s || 0)));
    };
    svg.addEventListener('pointerdown', (ev) => {
      svg.dataset.drag = '1';
      try { svg.setPointerCapture(ev.pointerId); } catch (e) {}
      seek(ev);
    });
    svg.addEventListener('pointermove', (ev) => { if (svg.dataset.drag === '1') seek(ev); });
    const endDrag = () => { delete svg.dataset.drag; };
    svg.addEventListener('pointerup', endDrag);
    svg.addEventListener('pointercancel', endDrag);
  });
  $$('.story-item, .incident-card, .incident-row').forEach((el) => el.addEventListener('click', () => {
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
        toast(L('No se pudo cargar la misión'));
        return;
      }
    }
    if (state.compareId === id && location.hash.startsWith('#/vuelo')) await renderMission();
  };
  const video = $('#mission-video');
  if (video) {
    video.addEventListener('timeupdate', () => { if (!video.paused && !video.seeking) setCursor(video.currentTime, true); });
    video.addEventListener('error', () => toast(L('No se pudo cargar el vídeo.')));
  }
}
function stopPlay() { if (state.raf) cancelAnimationFrame(state.raf); state.raf = 0; state.playing = false; const b = $('#play-btn'); if (b) b.textContent = '▶'; }
function togglePlay(d) {
  const video = $('#mission-video');
  if (video) { if (video.paused) video.play().catch(() => toast(L('No se pudo reproducir el vídeo'))); else video.pause(); return; }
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
  if (kind === 'video') return L('Todavía no hay vídeos de misión. Cuando la app grabe un vuelo aparecerá aquí.');
  if (kind === 'photo') return L('Todavía no hay fotos. Pulsa P en la cabina para guardar una.');
  return L('Todavía no hay avistamientos guardados. La visión los archiva cuando detecta fauna.');
}
function videoCardHtml(i) {
  return `<button type="button" class="gal-card" data-kind="video" data-media="${attr(i.id)}"><span class="gal-thumb"><span class="play" aria-hidden="true">▶</span><span class="duration">${clock(i.duration_s)}</span></span><span class="gal-meta"><b>${esc(i.title || L('Vídeo'))}</b><span>${fmtStamp(i.time)} · ${esc(i.source || '—')}</span></span></button>`;
}
function photoCardHtml(i) {
  return `<button type="button" class="gal-card" data-kind="photo" data-media="${attr(i.id)}"><span class="gal-thumb"><img src="${attr(i.thumb_url)}" alt="${esc(L('Foto del {stamp}', { stamp: fmtStamp(i.time) }))}" loading="lazy"></span><span class="gal-meta"><b>${esc(i.mission || L('Foto'))}</b><span>${fmtStamp(i.time)}</span></span></button>`;
}
function sightingCardHtml(i) {
  const conf = Number.isFinite(i.confidence) ? `${Math.round(i.confidence * 100)} %` : '—';
  return `<button type="button" class="gal-card" data-kind="sighting" data-media="${attr(i.id)}"><span class="gal-thumb"><img src="${attr(i.thumb_url)}" alt="${esc(L('Avistamiento del {stamp}', { stamp: fmtStamp(i.time) }))}" loading="lazy"><span class="badge">${conf}</span></span><span class="gal-meta"><b>${esc(i.model || L('Avistamiento'))}</b><span>${fmtStamp(i.time)} · ${esc(i.source || i.origin || '—')}</span></span></button>`;
}
function shelf(title, kind, items, cardFn) {
  const body = items.length ? `<div class="gal-grid">${items.map(cardFn).join('')}</div>` : `<div class="empty">${esc(emptyShelf(kind))}</div>`;
  return `<section class="card gal-section"><div class="gallery-head"><h2>${title}</h2><span class="meta">${items.length}</span></div>${body}</section>`;
}
async function renderGallery() {
  const gen = ++state.renderGen;
  navActive('gallery'); setCrumb([L('Galería')]); setTop(null);
  stopLive(); stopPlay();
  let mediaError = false;
  try { await loadMedia(); } catch (e) { if (e.message === 'unauthorized') return; mediaError = true; }
  if (gen !== state.renderGen) return;
  const view = $('#view');
  if (mediaError) {
    view.innerHTML = `<div class="row-head"><div><h1>${L('Galería')}</h1><p class="sub">${L('No se pudo leer la carpeta de medios.')}</p></div></div><div class="card"><div class="empty">${L('No se pudo cargar la galería ahora mismo.')}<br><br><button class="btn" id="gallery-retry" type="button">${L('Reintentar')}</button></div></div>`;
    const retry = $('#gallery-retry'); if (retry) retry.onclick = () => { state.media = null; renderGallery(); };
    return;
  }
  const items = filteredMedia();
  const videos = items.filter((i) => i.kind === 'video');
  const photos = items.filter((i) => i.kind === 'photo');
  const sightings = items.filter((i) => i.kind === 'sighting');
  const g = state.galleryFilter;
  const allSources = mediaSources();
  const srcSel = `<select id="gallery-source" class="source-select source-desktop" aria-label="${L('Filtrar por fuente')}"><option value="">${L('Todas las fuentes')}</option>${allSources.map((src) => `<option value="${attr(src)}"${g.source === src ? ' selected' : ''}>${esc(src)}</option>`).join('')}</select>`;
  view.innerHTML = `<div class="row-head"><div><h1>${L('Galería')}</h1><p class="sub">${L('{v} vídeos · {p} fotos · {s} avistamientos · {range}', { v: videos.length, p: photos.length, s: sightings.length, range: g.days ? L('últimos {n} días', { n: g.days }) : L('todo') })}</p></div>
    <div class="row-actions">${daysSeg('gallery-days', g.days)}${srcSel}<button class="btn filters-mobile" id="open-filters" type="button">${L('Filtros')}</button></div></div>
    ${filterChips('gallery')}
    <div class="stack">${shelf(L('Vídeos'), 'video', videos, videoCardHtml)}${shelf(L('Fotos'), 'photo', photos, photoCardHtml)}${shelf(L('Avistamientos'), 'sighting', sightings, sightingCardHtml)}</div>`;
  const seg = $('#gallery-days');
  if (seg) $$('button', seg).forEach((b) => b.onclick = () => { state.galleryFilter.days = Number(b.dataset.days) || 0; renderGallery(); });
  const srcPick = $('#gallery-source'); if (srcPick) srcPick.onchange = () => { state.galleryFilter.source = srcPick.value; renderGallery(); };
  const fb = $('#open-filters'); if (fb) fb.onclick = () => openFilterSheet('gallery');
  bindFilterChips(view, 'gallery');
  $$('.gal-card', view).forEach((card) => {
    card.onclick = () => openMedia(card.dataset.media);
  });
  $$('.gal-thumb img', view).forEach((img) => img.addEventListener('error', () => { const th = img.closest('.gal-thumb'); if (th) th.classList.add('broken'); }, { once: true }));
}
function findMedia(id) { return ((state.media && state.media.items) || []).find((i) => i.id === id) || null; }
function openMedia(id) {
  const item = findMedia(id); if (!item) return;
  const list = filteredMedia();
  let idx = list.findIndex((i) => i.id === item.id);
  if (idx < 0) { list.push(item); idx = list.length - 1; }
  state.galleryItems = list; state.galleryIndex = idx;
  if (!state.mediaOpen || state.mediaOpen.id !== item.id) state.videoVariant = 0;
  state.mediaOpen = item;
  const oldVideo = $('#modal-video'); if (oldVideo) { try { oldVideo.pause(); } catch (e) {} }
  const body = $('#media-modal-body');
  let title = L('Detalle'), media = '', meta = '', actions = '', download = '';
  if (item.kind === 'video') {
    title = item.title || L('Vídeo');
    const variants = (item.variants && item.variants.length) ? item.variants : [{ kind: 'video-clean', url: item.url, name: item.name, size: item.size }];
    if (state.videoVariant >= variants.length) state.videoVariant = 0;
    const v = variants[state.videoVariant];
    const toggles = variants.length > 1 ? `<div class="seg mb" id="variant-seg">${variants.map((x, i) => `<button type="button" data-variant="${i}" class="${i === state.videoVariant ? 'on' : ''}">${x.kind === 'video-hud' ? 'HUD' : L('Limpio')}</button>`).join('')}</div>` : '';
    media = `${toggles}<div class="modal-media"><video id="modal-video" controls playsinline preload="metadata" src="${attr(v.url)}"></video></div>`;
    meta = `<div class="modal-meta"><div><span>${L('Fecha')}</span><b>${esc(fmtDate({ start: item.time, date: '' }))}</b></div><div><span>${L('Duración')}</span><b>${clock(item.duration_s)}</b></div><div><span>${L('Tamaño')}</span><b>${fmtBytes(item.size || 0)}</b></div><div><span>${L('Misión')}</span><b>${esc(item.title || '—')}</b></div><div><span>${L('Fuente')}</span><b>${esc(item.source || '—')}</b></div><div><span>${L('Versión')}</span><b>${esc(v.name || '—')}</b></div></div>`;
    actions = item.mission_id ? `<a class="btn" href="#/vuelo/${encodeURIComponent(item.mission_id)}" id="media-vuelo">${L('Abrir vuelo')}</a>` : '';
    download = `<a class="btn ghost" href="${attr(v.url)}" download="${attr(v.name || 'video.mp4')}">${L('Descargar')}</a>`;
  } else if (item.kind === 'photo') {
    title = item.mission || L('Foto');
    media = `<div class="modal-media"><img src="${attr(item.url)}" alt="${esc(L('Foto del {stamp}', { stamp: fmtStamp(item.time) }))}"></div>`;
    meta = `<div class="modal-meta"><div><span>${L('Fecha')}</span><b>${esc(fmtDate({ start: item.time, date: '' }))}</b></div><div><span>${L('Misión')}</span><b>${esc(item.mission || '—')}</b></div><div><span>${L('Tamaño')}</span><b>${fmtBytes(item.size || 0)}</b></div><div><span>Archivo</span><b>${esc(item.name)}</b></div><div><span>${L('Fuente')}</span><b>${esc(item.source || '—')}</b></div></div>`;
    actions = item.mission_id ? `<a class="btn" href="#/vuelo/${encodeURIComponent(item.mission_id)}" id="media-vuelo">${L('Abrir vuelo')}</a>` : '';
    download = `<a class="btn ghost" href="${attr(item.url)}" download="${attr(item.name || 'foto.png')}">${L('Descargar')}</a>`;
  } else {
    title = item.model || L('Avistamiento');
    const hasCoords = Number.isFinite(item.lat) && Number.isFinite(item.lon);
    const coords = hasCoords ? `${Number(item.lat).toFixed(5)}, ${Number(item.lon).toFixed(5)}` : L('Sin coordenada');
    media = `<div class="modal-media"><img src="${attr(item.url)}" alt="${esc(L('Avistamiento del {stamp}', { stamp: fmtStamp(item.time) }))}"></div>`;
    meta = `<div class="modal-meta"><div><span>${L('Fecha')}</span><b>${esc(fmtStamp(item.time))}</b></div><div><span>${L('Confianza')}</span><b>${Number.isFinite(item.confidence) ? Math.round(item.confidence * 100) + ' %' : '—'}</b></div><div><span>${L('Modelo')}</span><b>${esc(item.model || '—')}</b></div><div><span>${L('Fuente')}</span><b>${esc(item.source || '—')}</b></div><div><span>${L('Origen')}</span><b>${esc(item.origin || '—')}</b></div><div><span>${L('Coordenada')}</span><b>${esc(coords)}</b></div><div><span>${L('Altura')}</span><b>${Number.isFinite(item.height_m) ? fmtAlt(item.height_m) : '—'}</b></div><div><span>${L('Misión')}</span><b>${esc(item.mission || L('Sin misión'))}</b></div></div>`;
    actions = (item.mission_id ? `<a class="btn" href="#/vuelo/${encodeURIComponent(item.mission_id)}" id="media-vuelo">${L('Abrir vuelo')}</a>` : '') +
      (hasCoords ? `<button class="btn ghost" id="copy-coords" type="button">${L('Copiar coordenada')}</button>` : '');
    download = `<a class="btn ghost" href="${attr(item.url)}" download="${attr((item.name || 'avistamiento') + '.png')}">${L('Descargar')}</a>`;
  }
  const nav = list.length > 1 ? `<div class="media-nav"><button class="btn ghost sm" id="media-prev" type="button" aria-label="${L('Anterior')}">${L('← Anterior')}</button><span class="media-count">${idx + 1} / ${list.length}</span><button class="btn ghost sm" id="media-next" type="button" aria-label="${L('Siguiente')}">${L('Siguiente →')}</button></div>` : '';
  body.innerHTML = `<div class="modal-head"><h2 id="media-title">${esc(title)}</h2><button class="modal-close" id="media-close" type="button" aria-label="${L('Cerrar')}">×</button></div>${media}${meta}<div class="modal-actions">${nav}${actions}${download}<button class="btn ghost" id="media-close-2" type="button">${L('Cerrar')}</button></div>`;
  const modal = $('#media-modal');
  if (modal.classList.contains('hidden')) state.focusReturn = document.activeElement;
  modal.classList.remove('hidden');
  const close = () => closeModal();
  const closeBtn = $('#media-close'); if (closeBtn) closeBtn.focus();
  $('#media-close').onclick = close; $('#media-close-2').onclick = close;
  const vuelo = $('#media-vuelo'); if (vuelo) vuelo.onclick = () => closeModal();
  const prev = $('#media-prev'), next = $('#media-next');
  const step = (dir) => {
    if (!state.galleryItems.length) return;
    const n = state.galleryItems.length;
    const target = state.galleryItems[(state.galleryIndex + dir + n) % n];
    if (target) openMedia(target.id);
  };
  if (prev) prev.onclick = () => step(-1);
  if (next) next.onclick = () => step(1);
  const copy = $('#copy-coords');
  if (copy && state.mediaOpen && Number.isFinite(state.mediaOpen.lat)) {
    copy.onclick = async () => {
      const text = `${Number(state.mediaOpen.lat).toFixed(5)}, ${Number(state.mediaOpen.lon).toFixed(5)}`;
      try { await navigator.clipboard.writeText(text); toast(L('Coordenada copiada'), 'ok'); } catch (e) { toast(L('No se pudo copiar la coordenada'), 'warn'); }
    };
  }
  $$('#variant-seg button').forEach((b) => b.onclick = () => { state.videoVariant = Number(b.dataset.variant) || 0; openMedia(id); });
  const modalImg = $('.modal-media img'); if (modalImg) modalImg.addEventListener('error', () => { const wrap = modalImg.parentElement; if (wrap) { wrap.innerHTML = `<div class="empty">${L('No se pudo cargar la imagen')}</div>`; } }, { once: true });
}
function closeModal() {
  const v = $('#modal-video');
  if (v) { try { v.pause(); v.removeAttribute('src'); v.load(); } catch (e) {} }
  const m = $('#media-modal'); if (m) { const wasOpen = !m.classList.contains('hidden'); m.classList.add('hidden'); if (wasOpen && state.focusReturn && state.focusReturn.focus) state.focusReturn.focus(); }
  state.focusReturn = null;
  state.mediaOpen = null;
  state.galleryIndex = -1;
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
    el.innerHTML = [`<button type="button" data-source="" class="${!state.sheet.source ? 'on' : ''}">${L('Todas')}</button>`].concat(names.map((n) => `<button type="button" data-source="${attr(n)}" class="${state.sheet.source === n ? 'on' : ''}">${esc(n)}</button>`)).join('');
    $$('button', el).forEach((b) => b.onclick = () => { state.sheet.source = b.dataset.source; renderSheet(); });
  }
}
function applyFilterSheet() {
  const f = state.sheet.target === 'gallery' ? state.galleryFilter : state.filter;
  f.days = state.sheet.days; f.source = state.sheet.source;
  const target = state.sheet.target;
  closeFilterSheet();
  if (target === 'gallery') renderGallery();
  else loadList().then(renderHistoryIfHere).catch(() => toast(L('No se pudo filtrar')));
}
async function refreshLiveCard() {
  const card = $('#live-card'); if (!card) return;
  try {
    const live = await api('/api/live');
    state.live = live;
    const fresh = live && live.updated && (Date.now() / 1000 - live.updated) < 8 && live.stage;
    if (!fresh) { card.classList.add('hidden'); return; }
    card.classList.remove('hidden');
    const linkLabel = { good: L('Bueno'), fair: L('Regular'), poor: L('Malo'), unknown: L('Sin datos'), off: L('Sin enlace') }[live.link] || '—';
    const wind = Number.isFinite(live.wind_ms) ? `${live.wind_ms} m/s` : (live.weather === 'off' ? L('Apagado') : L('Sin datos'));
    const enaire = live.enaire === 'off' ? L('Apagado') : (live.enaire_label || L('Sin comprobar'));
    const stage = live.stage === 'demo' ? L('Simulador') : live.stage === 'live' ? L('Enlace activo') : L('En tierra');
    const battery = Number.isFinite(live.battery) ? Math.max(0, Math.min(100, Math.round(live.battery))) : null;
    const age = Math.max(0, Math.round(Date.now() / 1000 - Number(live.updated || 0)));
    card.innerHTML = `<div class="card-head"><h2>${L('Cabina en vivo')}</h2><span class="meta">${L('solo lectura')}</span></div>
      <p class="live-stage"><span class="live-dot ${attr(live.stage)}"></span>${esc(stage)}${live.method ? ' · ' + esc(live.method) : ''}</p>
      <div class="live-grid">
        <div><span>${L('Batería')}</span><b>${battery !== null ? `<span class="live-batt"><i><b data-w="${battery}"></b></i>${battery} %</span>` : '—'}</b></div>
        <div><span>${L('Enlace')}</span><b>${esc(linkLabel)}</b></div>
        <div><span>${L('Viento')}</span><b>${esc(wind)}</b></div>
        <div><span>ENAIRE</span><b>${esc(enaire)}</b></div>
      </div>
      <p class="live-foot"><span>${L('Actualizado hace {n} s', { n: age })}</span><span>${L('Sin controles de vuelo')}</span></p>`;
    applyBars(card);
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

async function renderAccount() {
  navActive('account'); setCrumb([L('Cuenta'), L('Nube y seguridad')]); setTop(null); stopLive(); stopPlay();
  const s = state.session || {};
  const cloud = !!(s.cloud || s.scope === 'cloud');
  const local = !!s.local;
  const user = s.user || {};
  const host = location.host || '127.0.0.1';
  const scopeLabel = { local: L('Solo este equipo'), lan: L('Red local'), tailscale: 'Tailscale' }[s.scope] || L('Panel local');
  const name = cloud ? (user.name || user.email || L('Cuenta en la nube')) : (local ? L('El equipo local') : (s.device || L('Dispositivo emparejado')));
  const account = cloud ? (user.email || '') : host;
  const providers = (Array.isArray(s.providers) ? s.providers : []).filter((p) => p !== 'dev');
  const provLabels = providers.map((p) => (p === 'github' ? 'GitHub' : p === 'google' ? 'Google' : String(p)));
  const q = s.quota || {};
  const limit = Number(q.limit) || 0, used = Number(q.used) || 0;
  const pct = limit > 0 ? Math.max(0, Math.min(100, Math.round((used / limit) * 100))) : 0;
  const pctLabel = used > 0 && pct === 0 ? '<1' : String(pct);
  const identity = `<div class="card account-identity">
    <div class="account-id-head"><span class="avatar-lg" aria-hidden="true">${esc(initials(name, account))}</span><div><h2>${esc(name)}</h2><span class="email">${esc(account)}</span></div></div>
    <div class="account-badges"><span class="chip solo">${L('SOLO LECTURA')}</span>${cloud && provLabels.length ? `<span class="chip on">${esc(provLabels.join(' · ').toUpperCase())} · ${L('ACCESO')}</span>` : ''}${cloud ? '<span class="chip">COMETAPP CLOUD</span>' : `<span class="chip">${esc(scopeLabel.toUpperCase())}</span>`}</div>
    <div class="account-meta-grid">
      <div><span>${cloud ? L('Sesión') : L('Dispositivo')}</span><b>${cloud ? L('Navegador · 30 días') : esc(s.device || L('Sesión local'))}</b><small>${cloud ? 'Cookie HttpOnly; SameSite=Lax' : 'Cookie HttpOnly; SameSite=Strict'}</small></div>
      <div><span>${cloud ? L('Acceso') : L('Alcance')}</span><b>${cloud ? (provLabels.length ? esc(provLabels.join(', ')) : L('Cuenta vinculada')) : esc(scopeLabel)}</b><small>${cloud ? L('Google o GitHub con el mismo correo verificado') : L('Sin cuenta y sin salir de tu equipo o red')}</small></div>
    </div>
  </div>`;
  const rules = cloud
    ? [L('Cada cuenta solo ve sus objetos (u/&lt;uid&gt;/).'), L('Los tokens de sesión y equipo solo se guardan como hash SHA-256.'), L('R2 es privado; descargas y miniaturas van bajo demanda.'), L('Eliminar cuenta borra objetos, dispositivos, sesiones e identidades.')]
    : [L('El panel lee tu carpeta de vuelos y no la modifica.'), L('La cookie de sesión es HttpOnly y SameSite=Strict; el token solo se guarda como hash SHA-256.'), L('Sin conexiones salientes: no vuela, no graba y no cambia ajustes.'), L('Desconectar invalida esta sesión; el panel se apaga desde Cometa.')];
  const privacy = `<div class="card"><div class="card-head"><h2>${L('Privacidad y control')}</h2><span class="meta">${cloud ? L('4 REGLAS') : L('PANEL LOCAL')}</span></div><ul class="account-rules">${rules.map((r) => `<li>${r}</li>`).join('')}</ul></div>`;
  const quotaCard = cloud
    ? `<div class="card"><div class="card-head"><h2>${L('Uso de la nube')}</h2><span class="meta">${fmtBytes(used)} / ${fmtBytes(limit)} · ${pctLabel} %</span></div>
        <div class="quota-lg ${pct >= 90 ? 'warn' : ''}"><div class="bar"><i data-w="${pct || (used > 0 ? 1 : 0)}"></i></div><div class="figures"><b>${fmtBytes(used)}</b><span>${L('de {used} · {pct} %', { used: fmtBytes(limit), pct: pctLabel })}</span></div></div>
        <p class="quota-note">${L('Una cuota de 1 GiB por cuenta, compartida entre Google y GitHub con el mismo correo verificado. Cada archivo vive bajo')} <span class="mono">u/&lt;id&gt;/</span> ${L('y solo lo ve tu cuenta.')}</p></div>`
    : `<div class="card"><div class="card-head"><h2>${L('Panel local')}</h2><span class="meta">${L('SIN CUOTA')}</span></div>
        <p class="quota-note">${L('Este panel lee tu carpeta de vuelos sin copiarla y sin cuenta. No sincroniza entre equipos ni sale de {scope}.', { scope: local ? L('este equipo') : L('tu red o tailnet') })}</p></div>`;
  const syncCard = cloud
    ? `<div class="card"><div class="card-head"><h2>${L('Cómo se sincroniza')}</h2><span class="meta">${L('COPIA ACUMULATIVA')}</span></div>
        <div class="account-sync"><div><span>01</span><b>${L('Equipo')}</b><small>${L('Cometa escritorio')}</small></div><div><span>02</span><b>${L('Manifiesto')}</b><small>${L('solo lo que elijas')}</small></div><div><span>03</span><b>${L('R2 privado')}</b><small>bajo u/&lt;id&gt;/</small></div><div><span>04</span><b>${L('Panel')}</b><small>${L('solo lectura')}</small></div></div>
        <p class="quota-note">${L('La app sube historial, rutas, gráficas y descargables; vídeos, fotos y avistamientos son opcionales. La nube es una copia acumulativa y nunca toca tu carpeta local.')}</p></div>`
    : '';
  const actions = cloud
    ? `<div class="card"><div class="card-head"><h2>${L('Cuenta y seguridad')}</h2><span class="meta">${L('NUBE')}</span></div><p class="quota-note">${L('Eliminar la cuenta borra tu copia en la nube de inmediato y no se puede deshacer. La copia local y el panel local no se tocan.')}</p><div class="account-actions"><button class="btn ghost" id="account-logout" type="button">${L('Cerrar sesión')}</button><button class="btn danger" id="account-delete" type="button">${L('Eliminar cuenta')}</button></div></div>`
    : `<div class="card"><div class="card-head"><h2>${L('Sesión')}</h2><span class="meta">${L('PANEL LOCAL')}</span></div><p class="quota-note">${L('Desconectar cierra esta sesión en el navegador. La app sigue funcionando igual y el panel se puede apagar desde Ajustes → Sistema.')}</p><div class="account-actions"><button class="btn ghost" id="account-logout" type="button">${L('Desconectar')}</button></div></div>`;
  const view = $('#view');
  view.innerHTML = `<div class="row-head"><div><h1>${cloud ? L('Cuenta y nube') : L('Cuenta del panel')}</h1><p class="sub">${cloud ? L('Una identidad, una cuota y una sola regla: la nube nunca vuela.') : L('Panel local de solo lectura. Sin cuenta y sin Internet.')}</p></div>
    <div class="row-actions"><span class="chip solo">${L('Solo lectura')}</span></div></div>
    <div class="account-grid"><div class="stack">${identity}${privacy}</div><div class="stack">${quotaCard}${syncCard}${actions}</div></div>`;
  applyBars(view);
  const lo = $('#account-logout'); if (lo) lo.onclick = logoutNow;
  const del = $('#account-delete'); if (del) del.onclick = deleteAccountNow;
  sessionCard();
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
  if (hash.startsWith('#/cuenta')) { await renderAccount(); return; }
  try {
    await loadList();
  } catch (e) {
    if (e.message === 'unauthorized') return;
    navActive('history'); setCrumb([L('Historial'), L('Misiones')]); setTop(null);
    const view = $('#view');
    view.innerHTML = `<div class="row-head"><div><h1>${L('Historial de vuelo')}</h1></div></div><div class="error-card"><h2>${L('No se pudo cargar el historial')}</h2><p class="sub">${esc(e.message === L('Sin conexión') ? L('No hay conexión con el panel.') : L('Comprueba la conexión e inténtalo de nuevo.'))}</p><button class="btn" id="retry-history" type="button">${L('Reintentar')}</button></div>`;
    const retry = $('#retry-history'); if (retry) retry.onclick = () => route().catch(() => {});
    return;
  }
  if (gen !== state.renderGen) return;
  if (!state.missions.length && !state.stored) {
    navActive('history'); setCrumb([L('Historial'), L('Misiones')]); setTop(null);
    const emptyText = state.cloud
      ? L('Todavía no hay vuelos en tu cuenta. Sincroniza una misión desde la app de Cometa y aparecerá aquí.')
      : L('Todavía no hay vuelos guardados en este equipo. Cuando Cometa guarde una misión aparecerá aquí.');
    $('#view').innerHTML = `<div class="card"><h1>${L('Historial de vuelo')}</h1><p class="sub">${esc(emptyText)}</p></div>`;
    return;
  }
  await renderHistory();
}

function visibleOverlay() {
  for (const id of ['confirm-modal', 'shortcuts-modal', 'media-modal', 'filter-sheet']) {
    const el = document.getElementById(id);
    if (el && !el.classList.contains('hidden')) return el;
  }
  return null;
}
function trapFocus(ev, root) {
  const items = $$('a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])', root)
    .filter((el) => el.offsetParent !== null);
  if (!items.length) return;
  const first = items[0], last = items[items.length - 1];
  if (ev.shiftKey && document.activeElement === first) { ev.preventDefault(); last.focus(); }
  else if (!ev.shiftKey && document.activeElement === last) { ev.preventDefault(); first.focus(); }
}
function goFirstMission() {
  const m = state.missions.find((x) => x.has_gps) || state.missions[0];
  const id = state.currentId || (m && m.id);
  location.hash = id ? '#/vuelo/' + encodeURIComponent(id) : '#/vuelo';
}

function bindChrome() {
  const search = $('#search');
  const searchClear = $('#search-clear');
  const applySearch = async () => {
    if (!search) return;
    state.filter.q = search.value;
    updateSearchClear();
    if (!onHistoryRoute()) { location.hash = '#/'; return; }
    try { await loadList(); await renderHistoryIfHere(); } catch (e) { if (e.message !== 'unauthorized') toast(L('No se pudo cargar el historial'), 'warn'); }
  };
  if (search) {
    let timer;
    search.addEventListener('input', () => { clearTimeout(search._timer); search._timer = setTimeout(applySearch, 220); });
    search.addEventListener('focus', () => { if (window.matchMedia('(max-width: 900px)').matches) openDrawer(true); });
  }
  if (searchClear) searchClear.onclick = () => { if (!search) return; search.value = ''; clearTimeout(search._timer); applySearch(); search.focus(); };
  updateSearchClear();
  const refreshBtn = $('#refresh-btn');
  if (refreshBtn) refreshBtn.onclick = async () => {
    refreshBtn.classList.add('spin'); refreshBtn.disabled = true;
    state.details.clear(); state.media = null; state.mediaAt = 0;
    try {
      if (state.cloud) await refreshSession();
      await route();
      toast(L('Datos actualizados'), 'ok');
    } catch (e) {
      if (e.message !== 'unauthorized') toast(L('No se pudo actualizar'), 'warn');
    } finally {
      refreshBtn.classList.remove('spin'); refreshBtn.disabled = false;
    }
  };
  window.addEventListener('hashchange', () => { route().catch((e) => { if (e.message !== 'unauthorized') toast(L('Error al abrir la vista'), 'warn'); }); });
  const menu = $('#menu-btn'); if (menu) menu.onclick = () => openDrawer(!$('#side').classList.contains('open'));
  const bd = $('#drawer-backdrop'); if (bd) bd.onclick = () => openDrawer(false);
  $$('#side .nav-link').forEach((a) => a.addEventListener('click', () => openDrawer(false)));
  const fclose = $('#filter-close'); if (fclose) fclose.onclick = closeFilterSheet;
  const fbd = $('#filter-backdrop'); if (fbd) fbd.onclick = closeFilterSheet;
  const fapply = $('#filter-apply'); if (fapply) fapply.onclick = applyFilterSheet;
  const mbd = $('#media-backdrop'); if (mbd) mbd.onclick = closeModal;
  const cbd = $('#confirm-backdrop'); if (cbd) cbd.onclick = () => closeDialog($('#confirm-modal'));
  const sbd = $('#shortcuts-backdrop'); if (sbd) sbd.onclick = closeShortcuts;
  const sclose = $('#shortcuts-close'); if (sclose) sclose.onclick = closeShortcuts;
  const shortcutsBtn = $('#shortcuts-btn'); if (shortcutsBtn) shortcutsBtn.onclick = openShortcuts;
  window.addEventListener('online', () => { updateNetChip(); toast(L('Conexión recuperada'), 'ok'); });
  window.addEventListener('offline', () => { updateNetChip(); toast(L('Sin conexión. Los datos pueden no estar actualizados.'), 'warn'); });
  window.addEventListener('focus', () => { if (state.cloud && state.session && state.session.authenticated && document.visibilityState === 'visible') refreshSession(); });
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible' && state.cloud && state.session && state.session.authenticated) refreshSession(); });
  document.addEventListener('keydown', (ev) => {
    const target = ev.target;
    const typing = !!(target && (target.matches('input, textarea, select') || target.isContentEditable));
    const overlay = visibleOverlay();
    if (ev.key === 'Escape') {
      if (!$('#confirm-modal').classList.contains('hidden')) { closeDialog($('#confirm-modal')); return; }
      if (!$('#shortcuts-modal').classList.contains('hidden')) { closeShortcuts(); return; }
      if (!$('#media-modal').classList.contains('hidden')) { closeModal(); return; }
      if (!$('#filter-sheet').classList.contains('hidden')) { closeFilterSheet(); return; }
      if ($('#side').classList.contains('open')) { openDrawer(false); return; }
      if (typing && target.id === 'search' && target.value) {
        target.value = ''; state.filter.q = ''; updateSearchClear();
        if (onHistoryRoute()) loadList().then(renderHistoryIfHere).catch(() => {});
        ev.preventDefault();
      }
      return;
    }
    if (ev.key === 'Tab' && overlay) { trapFocus(ev, overlay); return; }
    if (typing || !state.session || !state.session.authenticated) return;
    if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
    if (overlay) {
      if (overlay.id === 'media-modal' && (ev.key === 'ArrowLeft' || ev.key === 'ArrowRight')) {
        ev.preventDefault();
        const btn = $(ev.key === 'ArrowLeft' ? '#media-prev' : '#media-next');
        if (btn) btn.click();
      }
      return;
    }
    if (ev.key === '?') { ev.preventDefault(); openShortcuts(); return; }
    if (ev.key === '/') {
      ev.preventDefault();
      if (window.matchMedia('(max-width: 900px)').matches) openDrawer(true);
      if (search) { search.focus(); search.select(); }
      return;
    }
    if (ev.key === 'g') { state.keyPrefix = 'g'; state.keyPrefixAt = Date.now(); return; }
    if (state.keyPrefix === 'g' && Date.now() - state.keyPrefixAt < 1200) {
      state.keyPrefix = '';
      const k = ev.key.toLowerCase();
      if (k === 'h') { location.hash = '#/'; return; }
      if (k === 'v' || k === 'f') { goFirstMission(); return; }
      if (k === 'a') { location.hash = '#/galeria'; return; }
      if (k === 'c') { location.hash = '#/cuenta'; return; }
    }
    if (ev.key === '1') { location.hash = '#/'; return; }
    if (ev.key === '2') { goFirstMission(); return; }
    if (ev.key === '3') { location.hash = '#/galeria'; return; }
    if (ev.key === '4') { location.hash = '#/cuenta'; return; }
    if (location.hash.startsWith('#/vuelo') && state.detail) {
      const dur = Number(state.detail.duration_s) || 0;
      if (ev.key === 'ArrowLeft') { ev.preventDefault(); setCursor(state.cursor - (ev.shiftKey ? 5 : 1)); return; }
      if (ev.key === 'ArrowRight') { ev.preventDefault(); setCursor(state.cursor + (ev.shiftKey ? 5 : 1)); return; }
      if (ev.key === 'Home') { ev.preventDefault(); setCursor(0); return; }
      if (ev.key === 'End') { ev.preventDefault(); setCursor(dur); return; }
      if (ev.key === ' ' && !(target && target.closest && target.closest('button, a, input, select, textarea'))) {
        ev.preventDefault(); togglePlay(state.detail); return;
      }
    }
  });
}

function bindLogin() {
  const form = $('#login-form');
  if (!form) return;
  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const err = $('#login-error'); err.textContent = '';
    const raw = $('#pair-code').value.replace(/\s+/g, '');
    if (!/^[0-9]{6}$/.test(raw)) { err.textContent = L('Escribe los 6 dígitos del código.'); return; }
    const submit = form.querySelector('button[type="submit"]');
    if (submit) submit.disabled = true;
    try {
      await api('/api/pair', { method: 'POST', body: { code: raw } });
      state.session = await api('/api/session');
      if (!state.session.authenticated) { err.textContent = L('El código no es válido.'); return; }
      showApp(); bindChromeOnce(); await route();
    } catch (e) {
      err.textContent = e.data && e.data.error === 'rate_limited' ? L('Demasiados intentos. Espera un minuto.') : (e.message === L('Sin conexión') || e.message === L('Error de red') || e.message === 'Sin conexión' || e.message === 'Error de red' ? L('No se pudo conectar con el panel.') : L('Código incorrecto o caducado.'));
    } finally {
      if (submit) submit.disabled = false;
    }
  });
  const input = $('#pair-code');
  if (input) {
    input.addEventListener('input', () => {
      const err = $('#login-error'); if (err) err.textContent = '';
      const digits = input.value.replace(/\D/g, '').slice(0, 6);
      input.value = digits.length > 3 ? `${digits.slice(0, 3)} ${digits.slice(3)}` : digits;
    });
  }
}
let chromeBound = false;
function bindChromeOnce() {
  if (chromeBound) return;
  chromeBound = true;
  bindChrome();
  clearInterval(state.sessionTimer);
  state.sessionTimer = setInterval(() => {
    if (state.cloud && state.session && state.session.authenticated && document.visibilityState === 'visible') refreshSession();
  }, 60000);
}

async function boot() {
  if (window.applyI18n) window.applyI18n();
  bindLogin();
  try {
    const session = await api('/api/session');
    state.cloud = !!(session.cloud || session.scope === 'cloud');
    state.providers = Array.isArray(session.providers) ? session.providers : [];
    state.session = session;
    if (!session.authenticated) { showLogin(session); return; }
    showApp(); bindChromeOnce();
    await route();
  } catch (e) {
    if (e.message !== 'unauthorized') { showLogin(); toast(e.message === L('Sin conexión') || e.message === L('Error de red') || e.message === 'Sin conexión' || e.message === 'Error de red' ? L('No se pudo conectar con el panel.') : L('No se pudo cargar el panel.'), 'warn'); }
  }
}
document.addEventListener('DOMContentLoaded', boot);
