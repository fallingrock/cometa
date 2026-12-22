import { useEffect, useState } from 'preact/hooks'
import { ask, call, useSlice } from '../bridge/client'
import { Button, Field, Segmented, Switch } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Note, Row, Section } from '../kit/layout'
import { Progress } from '../kit/lists'
import { Sure } from '../kit/overlay'
import { bytes, cx, figure } from '../lib/format'
import { msg, t } from '../lib/t'
import type { Cloud, Panel } from './links-types'
import type { Find } from './types'

export const FIND: Find[] = [
  { id: 'panel', title: msg('Panel web'), words: 'móvil tableta navegador QR Tailscale puerto' },
  { id: 'cloud', title: msg('Copia en la nube'), words: 'Cometa Cloud sincronizar cuenta' },
  { id: 'assistant', title: msg('Asistente'), words: 'IA proveedor clave modelo voz micrófono F12' },
]

const SCOPES = {
  local: msg('Solo se puede abrir en este ordenador.'),
  lan: msg('Pueden entrar, con el código, los equipos de tu misma red Wi-Fi.'),
  tailscale: msg('Pueden entrar, con el código, tus equipos conectados a tu red privada de Tailscale.'),
}

interface Pairing {
  code: string
  size: number
  path: string
}

/** The QR and the code, asked for only when the pilot wants to pair something. */
function Pair({ url }: { url: string }) {
  const [pairing, setPairing] = useState<Pairing | null>()
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new address brings a new code
  useEffect(() => {
    call<Pairing | null>('links.pairing').then(setPairing)
  }, [url])
  if (!pairing) return null
  const side = pairing.size + 8
  return (
    <div class="flex flex-wrap items-center gap-6 pt-4">
      {/* Dark on light, with its quiet zone: what cameras read. */}
      <svg
        class="size-52 shrink-0 bg-paper compact:size-44"
        viewBox={`-4 -4 ${side} ${side}`}
        shape-rendering="crispEdges"
        role="img"
        aria-label={t('Código QR para entrar en el panel')}
      >
        <path d={pairing.path} class="fill-ink" />
      </svg>
      <div class="min-w-0">
        <p class="text-paper-2">{t('Escanéalo con la cámara, o abre la dirección y escribe')}</p>
        <p class="display select-text text-d4 tabular-nums">{pairing.code}</p>
      </div>
    </div>
  )
}

function Port({ port }: { port: number }) {
  const [text, setText] = useState(String(port))
  const [error, setError] = useState<string | null>(null)
  useEffect(() => setText(String(port)), [port])
  return (
    <Row
      id="port"
      title={t('Puerto')}
      detail={error ?? t('Normalmente no hace falta cambiarlo.')}
      tone={error ? 'danger' : undefined}
    >
      <Field
        label={t('Puerto')}
        value={text}
        inputMode="numeric"
        maxLength={5}
        class="w-28 [&>label]:sr-only"
        onInput={setText}
        onCommit={async (value) => {
          const answer = await call<{ error: string | null }>('links.port', { port: Number(value) || 0 })
          setError(answer.error)
        }}
      />
    </Row>
  )
}

function seen(minutes: number) {
  if (minutes < 60) return t('Visto hace ~ min', minutes)
  if (minutes < 60 * 24) return t('Visto hace ~ h', Math.floor(minutes / 60))
  return t('Visto hace ~ d', Math.floor(minutes / 1440))
}

function WebPanel({ of }: { of: Panel }) {
  const [pairing, setPairing] = useState(false)
  return (
    <Section title={t('Panel web')}>
      <Row
        id="panel"
        title={t('Ver tus vuelos desde otro aparato')}
        detail={t('Una página de solo lectura que sirve este ordenador. No puede volar ni cambiar nada.')}
      >
        <Switch label={t('Panel web')} on={of.on} onChange={(on) => ask('links.panel', { on })} />
      </Row>
      {of.on && (
        <>
          <Row title={t('Quién puede entrar')} detail={t(SCOPES[of.scope])}>
            <Segmented
              label={t('Quién puede entrar')}
              value={of.scope}
              options={[
                { value: 'local', label: t('Este equipo') },
                { value: 'lan', label: t('Red local') },
                { value: 'tailscale', label: 'Tailscale' },
              ]}
              onChange={(to) => ask('links.scope', { to })}
            />
          </Row>
          <Port port={of.port} />
          {of.state === 'starting' && (
            <p class="flex items-center gap-2 py-4 text-paper-2" role="status">
              <Icon name="loader-circle" class="animate-spin" />
              {t('Abriendo el panel…')}
            </p>
          )}
          {of.state === 'error' && (
            <div class="pt-4">
              <Note tone="danger" title={t('El panel no se ha podido abrir')}>
                {of.error}
              </Note>
            </div>
          )}
          {of.state === 'active' && of.url && (
            <div class="pt-5">
              <p class="text-paper-2 text-sm">{t('Dirección del panel')}</p>
              <p class="display select-text break-all text-d2">{of.url}</p>
              <div class="flex flex-wrap gap-2 pt-3">
                <Button icon="external-link" onClick={() => ask('links.open')}>
                  {t('Abrir aquí')}
                </Button>
                <Button kind="quiet" icon="copy" onClick={() => ask('links.copy')}>
                  {t('Copiar')}
                </Button>
                {of.scope !== 'local' && (
                  <Button kind="quiet" icon="qr-code" pressed={pairing} onClick={() => setPairing(!pairing)}>
                    {pairing ? t('Ocultar el código') : t('Conectar un móvil o tableta')}
                  </Button>
                )}
              </div>
              {pairing && of.scope !== 'local' && <Pair url={of.url} />}
            </div>
          )}
          {!!of.devices.length && (
            <ul class="pt-5">
              <li class="border-line border-b pb-2 text-paper-2 text-sm">{t('Aparatos con acceso')}</li>
              {of.devices.map((device) => (
                <li key={device.id} class="flex min-h-16 items-center gap-4 border-line border-b py-2">
                  <Icon name="tablet-smartphone" class="shrink-0 text-paper-3" />
                  <div class="min-w-0 flex-1">
                    <div class="truncate font-medium">{device.name}</div>
                    <div class={cx('text-sm', device.connected ? 'text-mint' : 'text-paper-2')}>
                      {device.connected ? t('Conectado') : seen(device.minutes)}
                    </div>
                  </div>
                  <Button kind="quiet" onClick={() => ask('links.revoke', { id: device.id })}>
                    {t('Quitar el acceso')}
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </Section>
  )
}

function Login({ codeReady }: { codeReady: boolean }) {
  const [code, setCode] = useState<{ code: string; url: string } | null>(null)
  useEffect(() => {
    if (codeReady) call<{ code: string; url: string } | null>('cloud.code').then(setCode)
  }, [codeReady])
  return (
    <div class="grid justify-items-start gap-3 pt-4">
      {codeReady && code ? (
        <>
          <p class="text-paper-2">{t('Entra en tu cuenta y confirma este código')}</p>
          <p class="display select-text text-d4">{code.code}</p>
          <p class="select-text break-all text-paper-2 text-sm">{code.url}</p>
        </>
      ) : (
        <p class="flex items-center gap-2 text-paper-2" role="status">
          <Icon name="loader-circle" class="animate-spin" />
          {t('Pidiendo el código…')}
        </p>
      )}
      <div class="flex flex-wrap gap-2">
        {codeReady && (
          <Button kind="primary" icon="external-link" onClick={() => ask('cloud.authorize')}>
            {t('Abrir la página')}
          </Button>
        )}
        <Button kind="quiet" onClick={() => ask('cloud.cancel_login')}>
          {t('Cancelar')}
        </Button>
      </div>
    </div>
  )
}

const OPTIONS = [
  { key: 'auto', title: msg('Copiar solo, al terminar cada vuelo') },
  { key: 'videos', title: msg('Incluir los vídeos') },
  { key: 'photos', title: msg('Incluir las fotos') },
  { key: 'sightings', title: msg('Incluir los avistamientos') },
] as const

function Linked({ of }: { of: Cloud }) {
  const [unlinking, setUnlinking] = useState(false)
  const { quota } = of
  const when =
    of.syncedAgo == null
      ? t('Aún no se ha copiado nada desde que abriste Cometa')
      : of.syncedAgo < 60
        ? t('Última copia hace ~ min', of.syncedAgo)
        : t('Última copia hace ~ h', Math.floor(of.syncedAgo / 60))
  return (
    <>
      <Row title={of.account ?? t('Cuenta vinculada')} detail={of.on ? when : t('La copia está apagada')}>
        <Switch label={t('Copia en la nube')} on={of.on} onChange={(on) => ask('cloud.on', { on })} />
      </Row>
      {quota && (
        <div class="border-line border-b py-3">
          <p class="flex justify-between gap-4 text-sm">
            <span class={quota.warn ? 'text-amber' : 'text-paper-2'}>
              {quota.warn ? t('Queda poco espacio') : t('Espacio usado')}
            </span>
            <span class="tabular-nums">{t('~ usados de ~', bytes(quota.used), bytes(quota.total))}</span>
          </p>
          <div class="mt-2 h-1 bg-line-2" aria-hidden="true">
            <div
              class={cx('h-full', quota.warn ? 'bg-amber' : 'bg-paper')}
              style={{ width: `${Math.min(100, (quota.used / quota.total) * 100)}%` }}
            />
          </div>
        </div>
      )}
      {of.on && (
        <>
          <div class="grid justify-items-start gap-3 py-4">
            {of.syncing ? (
              <div class="w-full">
                <Progress label={of.status ?? t('Copiando…')} value={null} />
              </div>
            ) : (
              of.status && <p class="text-paper-2">{of.status}</p>
            )}
            {of.error && (
              <p class="flex gap-2 text-red" role="alert">
                <Icon name="triangle-alert" class="mt-0.5 shrink-0" />
                <span class="min-w-0 break-words">
                  {of.error}
                  {of.retryIn != null && ` ${t('Se volverá a intentar en ~ s.', of.retryIn)}`}
                </span>
              </p>
            )}
            {!!of.skipped && (
              <p class="text-amber">
                {t('~ archivos no caben en tu espacio y no se han copiado.', figure(of.skipped))}
              </p>
            )}
            {of.paused && of.auto && (
              <p class="text-paper-2">{t('Has parado la copia: no sigue sola hasta que la pidas.')}</p>
            )}
            {of.syncing ? (
              <Button onClick={() => ask('cloud.cancel_sync')}>{t('Parar la copia')}</Button>
            ) : (
              <Button icon="refresh-cw" onClick={() => ask('cloud.sync')}>
                {t('Copiar ahora')}
              </Button>
            )}
          </div>
          {OPTIONS.map(({ key, title }) => (
            <Row key={key} title={t(title)}>
              <Switch label={t(title)} on={of[key]} onChange={(on) => ask('cloud.option', { key, on })} />
            </Row>
          ))}
          <Row
            title={t('Tarjeta en directo')}
            detail={t(
              'Mientras Cometa está abierto envía batería, enlace, viento y el aviso de espacio aéreo, para verlos desde fuera. No envía la posición.',
            )}
          >
            <Switch
              label={t('Tarjeta en directo')}
              on={of.live}
              onChange={(on) => ask('cloud.option', { key: 'live', on })}
            />
          </Row>
        </>
      )}
      <div class="flex flex-wrap gap-2 pt-4">
        <Button icon="external-link" kind="quiet" onClick={() => ask('cloud.open')}>
          {t('Abrir mi cuenta')}
        </Button>
        <Button kind="quiet" onClick={() => setUnlinking(true)}>
          {t('Desvincular este equipo')}
        </Button>
      </div>
      {unlinking && (
        <Sure
          title={t('¿Desvincular este equipo?')}
          yes={t('Desvincular')}
          onYes={() => ask('cloud.unlink')}
          onClose={() => setUnlinking(false)}
        >
          <p>
            {t(
              'Dejará de copiar. Lo que ya está en tu cuenta se queda allí y tus vuelos siguen en este equipo.',
            )}
          </p>
        </Sure>
      )}
    </>
  )
}

function CloudCopy({ of }: { of: Cloud }) {
  return (
    <Section title={t('Copia en la nube')}>
      <div id="cloud">
        {of.state === 'linked' ? (
          <Linked of={of} />
        ) : of.state === 'waiting' ? (
          <Login codeReady={of.codeReady} />
        ) : (
          <div class="grid justify-items-start gap-3 pt-4">
            <p class="max-w-prose text-paper-2">
              {t(
                'Guarda en tu cuenta de Cometa Cloud los vuelos, con su recorrido, y las fotos y vídeos que elijas. Hasta que no lo vincules no sale nada.',
              )}
            </p>
            {of.error && <p class="text-red">{of.error}</p>}
            <Button kind="primary" icon="cloud" onClick={() => ask('cloud.login')}>
              {t('Vincular este equipo')}
            </Button>
          </div>
        )}
      </div>
    </Section>
  )
}

/** Settings → Links: the web panel and the cloud. */
export default function Links() {
  const of = useSlice('links')
  if (!of) return null
  return (
    <div class="max-w-180">
      <WebPanel of={of.panel} />
      <CloudCopy of={of.cloud} />
      <Section title={t('Asistente')}>
        <Row
          id="assistant"
          title={t('Preguntas, proveedor de IA y voz')}
          detail={t('Se eligen en su propia página.')}
        >
          <Button onClick={() => ask('page', { to: 'assistant' })}>{t('Abrir el asistente')}</Button>
        </Row>
      </Section>
    </div>
  )
}
