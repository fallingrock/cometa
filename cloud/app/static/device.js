'use strict';
(async () => {
  const L = window.L || ((s) => s);
  if (window.applyI18n) window.applyI18n();
  document.title = L('Cometa · Autorizar equipo');
  const $ = (id) => document.getElementById(id);
  const status = $('device-status');
  const params = new URLSearchParams(location.search);
  const codeInput = $('device-code');
  if (params.get('code')) codeInput.value = params.get('code').toUpperCase();
  const setStatus = (text, ok) => { status.textContent = text; status.style.color = ok ? '#8ed7b4' : ''; };
  const next = encodeURIComponent('/device.html' + location.search);
  let session;
  try {
    const res = await fetch('/api/session', { credentials: 'same-origin' });
    session = await res.json();
  } catch {
    setStatus(L('No se pudo contactar con Cometapp. Inténtalo de nuevo.'));
    return;
  }
  if (!session.authenticated) {
    $('device-login').classList.remove('hidden');
    $('device-approve').classList.add('hidden');
    const providers = session.providers || [];
    for (const [id, href] of [['device-github', '/auth/github?next='], ['device-google', '/auth/google?next=']]) {
      const el = $(id);
      if (!el) continue;
      const name = id.endsWith('github') ? 'github' : 'google';
      if (!providers.includes(name)) { el.classList.add('hidden'); continue; }
      el.href = href + next;
    }
    // Dev/local login is offered only when the Worker exposes it.
    if (providers.includes('dev')) {
      const a = document.createElement('a');
      a.className = 'btn';
      a.href = '/auth/dev?next=' + next;
      a.textContent = L('Entrar en desarrollo');
      $('device-login').appendChild(a);
    }
    return;
  }
  $('device-login').classList.add('hidden');
  $('device-approve').classList.remove('hidden');
  $('device-user').textContent = L('Sesión: ') + (session.user ? (session.user.email || session.user.name) : session.device || '');
  const approve = async (action) => {
    const code = codeInput.value.trim().toUpperCase();
    if (!/^[A-Z0-9]{4}-?[A-Z0-9]{4}$/.test(code)) { setStatus(L('Escribe el código de 8 caracteres que muestra la app.')); return; }
    setStatus('');
    try {
      const res = await fetch('/api/device/approve', {
        method: 'POST', credentials: 'same-origin', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ code, action }),
      });
      const data = await res.json();
      if (!res.ok) {
        const messages = { expired_code: L('El código ha caducado. Genera otro en la app.'), already_used: L('Ese código ya se ha usado.'), invalid_code: L('Código no válido.') };
        setStatus(messages[data.error] || L('No se pudo autorizar el equipo.'));
        return;
      }
      if (data.approved === false) { setStatus(L('Equipo denegado.'), true); $('device-ok').disabled = true; $('device-deny').disabled = true; return; }
      $('device-ok').disabled = true; $('device-deny').disabled = true;
      setStatus(L('Equipo autorizado. Ya puedes volver a la app de Cometa.'), true);
    } catch { setStatus(L('No se pudo contactar con Cometapp. Inténtalo de nuevo.')); }
  };
  $('device-ok').onclick = () => approve('approve');
  $('device-deny').onclick = () => approve('deny');
})();
