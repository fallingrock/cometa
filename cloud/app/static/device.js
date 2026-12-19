'use strict';
(async () => {
  const L = window.L || ((s, v) => (v ? s.replace(/\{(\w+)\}/g, (m, k) => (k in v ? v[k] : m)) : s));
  if (window.applyI18n) window.applyI18n();
  document.title = L('Cometa · Autorizar equipo');
  const $ = (id) => document.getElementById(id);
  const show = (id, on) => $(id).classList.toggle('hidden', !on);
  const title = $('device-title'), intro = $('device-intro'), status = $('device-status');
  const codeInput = $('device-code'), ok = $('device-ok'), deny = $('device-deny');
  const params = new URLSearchParams(location.search);
  const next = encodeURIComponent('/device.html' + location.search);

  // The server alphabet has no I, O, 0 or 1; strip everything else and format as ABCD-EFGH while typing.
  const clean = (s) => String(s || '').toUpperCase().replace(/[^A-HJ-NP-Z2-9]/g, '').slice(0, 8);
  const format = (raw) => (raw.length > 4 ? `${raw.slice(0, 4)}-${raw.slice(4)}` : raw);
  const fieldError = $('device-error');
  // A rejected code is reported under the field; everything else goes to the status line at the bottom.
  const setStatus = (text, tone, field) => {
    const onField = !!text && tone === 'bad' && !!field;
    fieldError.textContent = onField ? text : '';
    fieldError.classList.toggle('hidden', !onField);
    status.textContent = onField ? '' : (text || '');
    status.classList.remove('ok', 'bad');
    if (text && tone && !onField) status.classList.add(tone);
    status.setAttribute('role', tone === 'bad' ? 'alert' : 'status');
    if (onField) codeInput.setAttribute('aria-invalid', 'true'); else codeInput.removeAttribute('aria-invalid');
    codeInput.classList.toggle('invalid', onField);
    if (tone === 'bad') { const t = $('device-ticket'); t.classList.remove('login-error-hot'); void t.offsetWidth; t.classList.add('login-error-hot'); }
  };
  const heading = (t, p) => { title.textContent = t; intro.textContent = p; intro.classList.toggle('hidden', !p); };
  const busy = (on, label) => {
    ok.disabled = deny.disabled = on;
    if (on) { ok.setAttribute('aria-busy', 'true'); ok.textContent = label; }
    else { ok.removeAttribute('aria-busy'); ok.textContent = L('Autorizar este equipo'); }
  };

  codeInput.addEventListener('input', () => {
    const before = clean(codeInput.value.slice(0, codeInput.selectionStart ?? codeInput.value.length)).length;
    const raw = clean(codeInput.value);
    codeInput.value = format(raw);
    const pos = before > 4 ? before + 1 : before;
    try { codeInput.setSelectionRange(pos, pos); } catch { /* not focusable yet */ }
    if (codeInput.classList.contains('invalid')) setStatus('');
  });
  const prefill = clean(params.get('code'));
  if (prefill) codeInput.value = format(prefill);
  show('device-deny', !!prefill); // without a code in the link there is no request to deny

  // The page cannot work without knowing who is signed in: on any failure say so and offer a retry (a reload keeps ?code=).
  const unavailable = (text) => {
    heading(L('No se pudo abrir esta página'), text);
    show('device-login', false); show('device-approve', false); show('device-done', false); show('device-down', true);
    const retry = $('device-retry');
    retry.onclick = () => { retry.disabled = true; retry.setAttribute('aria-busy', 'true'); retry.textContent = L('Reintentando…'); location.reload(); };
    title.focus();
  };
  let session;
  try {
    const res = await fetch('/api/session', { credentials: 'same-origin' });
    if (!res.ok) { unavailable(res.status >= 500 ? L('Cometapp no pudo responder (HTTP {status}). Inténtalo de nuevo en un momento.', { status: res.status }) : L('No se pudo contactar con Cometapp. Inténtalo de nuevo.')); return; }
    session = await res.json();
    if (!session || typeof session.authenticated !== 'boolean') throw new Error('shape');
  } catch {
    unavailable(L('No se pudo contactar con Cometapp. Inténtalo de nuevo.'));
    return;
  }

  const signedOut = () => {
    heading(L('Entra para vincular este equipo'), L('Inicia sesión con la cuenta donde quieres ver sus vuelos.'));
    show('device-login', true); show('device-approve', false); show('device-done', false);
    const providers = session.providers || [];
    for (const [id, name] of [['device-github', 'github'], ['device-google', 'google']]) {
      const el = $(id);
      if (!providers.includes(name)) { el.classList.add('hidden'); continue; }
      el.href = `/auth/${name}?next=${next}`;
    }
    // Dev/local login is offered only when the Worker exposes it.
    if (providers.includes('dev') && !$('device-dev')) {
      const a = document.createElement('a');
      a.id = 'device-dev'; a.className = 'btn provider-btn';
      a.href = '/auth/dev?next=' + next;
      a.textContent = L('Entrar en desarrollo');
      $('device-login').querySelector('.provider-buttons').appendChild(a);
    }
    const first = $('device-login').querySelector('a:not(.hidden)');
    if (first) first.focus();
  };

  if (!session.authenticated) { signedOut(); return; }

  heading(L('Autorizar este equipo'), prefill ? L('Comprueba que el código coincide con el de la app de Cometa.') : L('Escribe el código que muestra la app de Cometa.'));
  show('device-login', false); show('device-approve', true);
  const who = session.user ? (session.user.email || session.user.name) : session.device || '';
  $('device-user').textContent = L('Sesión: {who}', { who });
  codeInput.focus();
  if (prefill.length === 8) ok.focus();

  $('device-switch').onclick = async () => {
    try { await fetch('/api/logout', { method: 'POST', credentials: 'same-origin', headers: { 'Content-Type': 'application/json' }, body: '{}' }); } catch { /* the reload shows the real state */ }
    location.reload();
  };

  const finish = (heading1, name, text) => {
    show('device-approve', false); show('device-done', true);
    heading(heading1, '');
    $('device-done-name').textContent = name || '';
    $('device-done-name').classList.toggle('hidden', !name);
    $('device-done-text').textContent = text;
    setStatus('');
    title.focus();
  };

  const approve = async (action) => {
    const raw = clean(codeInput.value);
    if (raw.length !== 8) { setStatus(L('Escribe el código de 8 caracteres que muestra la app.'), 'bad', true); codeInput.focus(); return; }
    setStatus('');
    busy(true, action === 'deny' ? L('Denegando…') : L('Autorizando…'));
    try {
      const res = await fetch('/api/device/approve', {
        method: 'POST', credentials: 'same-origin', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ code: format(raw), action }),
      });
      let data = {};
      try { data = await res.json(); } catch { data = {}; }
      if (res.status === 401) { session = { providers: session.providers }; signedOut(); setStatus(L('Tu sesión ha caducado. Vuelve a entrar.'), 'bad'); return; }
      if (!res.ok) {
        const messages = {
          expired_code: L('Este código caducó. Genera otro en la app.'),
          already_used: L('Ese código ya se ha usado. Genera otro en la app.'),
          invalid_code: L('Código no válido. Revisa los 8 caracteres.'),
          rate_limited: L('Demasiados intentos. Espera un minuto y vuelve a probar.'),
        };
        if (res.status === 429) data.error = 'rate_limited';
        const msg = messages[data.error] || (res.status >= 500 ? L('Cometapp no pudo responder (HTTP {status}). Inténtalo de nuevo en un momento.', { status: res.status }) : L('No se pudo autorizar el equipo.'));
        setStatus(msg, 'bad', res.status < 500);
        codeInput.focus();
        return;
      }
      if (data.approved === false) { finish(L('Equipo denegado'), '', L('No se ha vinculado nada. Ya puedes cerrar esta página.')); return; }
      const name = data.device && data.device.name ? data.device.name : '';
      finish(L('Equipo vinculado'), name, L('Vuelve a la app de Cometa; tus vuelos se subirán solos.'));
    } catch {
      setStatus(L('No se pudo contactar con Cometapp. Inténtalo de nuevo.'), 'bad');
    } finally {
      busy(false);
    }
  };
  $('device-approve').addEventListener('submit', (ev) => { ev.preventDefault(); approve('approve'); });
  deny.onclick = () => approve('deny');
})();
