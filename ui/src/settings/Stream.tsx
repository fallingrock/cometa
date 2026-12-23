import { useState } from 'preact/hooks'
import { ask, slice, useSlice } from '../bridge/client'
import { MAIN } from '../bridge/video'
import { Video } from '../cockpit/Stage'
import { Button, Field, Segmented, Select } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Fact, Note } from '../kit/layout'
import { Dialog } from '../kit/overlay'
import { clock, cx, figure } from '../lib/format'
import { msg, t } from '../lib/t'
import type { Stream as State } from './links-types'

const SIZES = ['1080p', '720p', '480p']
/** A real publisher only counts as on air while the program is receiving. */
const LINK = {
  connecting: { title: msg('Conectando'), detail: msg('Buscando el programa que recibe') },
  retrying: { title: msg('Sin conexión'), detail: msg('Se ha cortado. Reintentando') },
  no_encoder: {
    title: msg('No se está enviando'),
    detail: msg('Este equipo no tiene con qué codificar el vídeo: no llega nada al programa'),
  },
  sending: { title: msg('En directo'), detail: msg('El programa de este equipo está recibiendo') },
}

/** Where the picture goes, on the thread: Flare as far as it really gets. */
function Route({ of }: { of: State }) {
  const on = of.step === 'live' || (of.step === 'confirm' && !of.interrupted)
  const stops = [
    { name: 'Cometa', note: of.video ? t('Con imagen') : t('Sin imagen') },
    {
      name: of.rehearsal ? t('Ensayo') : t('Programa que recibe'),
      note: of.rehearsal ? t('No se abre ninguna conexión') : t('OBS u otro, en este equipo'),
    },
    { name: t('YouTube o Twitch'), note: t('Lo hace ese programa, no Cometa') },
  ]
  const reached = !on ? 0 : of.rehearsal || of.link !== 'sending' ? 0 : 1
  return (
    <ol class="grid grid-cols-3 pt-4">
      {stops.map((stop, i) => (
        <li key={stop.name} class="relative min-w-0 pt-6 pr-3">
          {i < 2 && (
            <span
              class={cx(
                'absolute top-1.5 right-0 left-3 border-t-2',
                i < reached ? 'border-flare' : i === 1 ? 'border-line-2 border-dashed' : 'border-line-2',
              )}
            />
          )}
          <span
            class={cx(
              'absolute top-0 left-0 size-3 rotate-45 border-2',
              i <= reached && of.video ? 'border-flare bg-flare' : 'border-line-2 bg-night',
            )}
          />
          <div class="font-medium">{stop.name}</div>
          <div class="text-paper-2 text-sm">{stop.note}</div>
        </li>
      ))}
    </ol>
  )
}

function Quality({ of }: { of: State }) {
  return (
    <>
      <div class="grid gap-1.5">
        <span class="text-paper-2 text-sm">{t('Imagen a 30 por segundo')}</span>
        <Segmented
          label={t('Tamaño de la imagen')}
          value={String(of.size)}
          options={SIZES.map((label, i) => ({ value: String(i), label }))}
          onChange={(to) => ask('stream.size', { to: Number(to) })}
        />
      </div>
      <div class="grid gap-1.5">
        <span class="text-paper-2 text-sm">{t('Calidad')}</span>
        <Select
          label={t('Calidad')}
          value={String(of.rate)}
          options={of.rates.map((kbps, i) => ({ value: String(i), label: `${figure(kbps / 1000, 1)} Mb/s` }))}
          onChange={(to) => ask('stream.rate', { to: Number(to) })}
        />
      </div>
      <p class="text-paper-2 text-sm">{t('La emisión va sin sonido: añádelo en el programa que recibe.')}</p>
    </>
  )
}

/** Destination and quality, before going on air. */
function Form({ of }: { of: State }) {
  const [server, setServer] = useState(of.server)
  const [key, setKey] = useState('')
  const ready = of.step === 'ready'
  const changed = () => ready && ask('stream.edit')
  const check = () => {
    ask('stream.review', { server, key })
    // Cometa keeps it in memory; the page forgets it at once.
    setKey('')
  }
  return (
    <form
      class="grid content-start gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        check()
      }}
    >
      <Field
        label={t('Dirección del programa que recibe')}
        value={server}
        inputMode="url"
        maxLength={320}
        onInput={(value) => {
          setServer(value)
          changed()
        }}
      />
      <Field
        label={t('Clave de emisión')}
        secret
        value={key}
        maxLength={128}
        placeholder={
          of.keySet
            ? t('Escrita')
            : of.rehearsal
              ? t('No hace falta para ensayar')
              : t('La que pida el programa')
        }
        hint={t('No se guarda: se borra al empezar o al salir de aquí.')}
        onInput={(value) => {
          setKey(value)
          changed()
        }}
      />
      <Quality of={of} />
      {of.error && (
        <p class="flex gap-2 text-amber text-sm" role="alert">
          <Icon name="triangle-alert" size={18} class="shrink-0" />
          {of.error}
        </p>
      )}
      {ready ? (
        <>
          {!of.rehearsal && (
            <p class="text-paper-2 text-sm">
              {t('Al empezar, la imagen sale de Cometa hacia ese programa.')}
            </p>
          )}
          <Button kind="primary" icon="radio-tower" onClick={() => ask('stream.start')}>
            {of.rehearsal ? t('Empezar el ensayo') : t('Empezar a emitir')}
          </Button>
        </>
      ) : (
        <Button kind="primary" type="submit">
          {t('Comprobar')}
        </Button>
      )}
    </form>
  )
}

/** On air, cut or asking to stop: one large time and how to end it. */
function OnAir({ of }: { of: State }) {
  const cut = of.interrupted
  const { metrics } = of
  const link = of.link && LINK[of.link]
  const bad = cut || (!!of.link && of.link !== 'sending')
  const stop = of.rehearsal ? t('Parar el ensayo') : t('Parar la emisión')
  return (
    <div class="grid content-start gap-4">
      <div>
        <p class={cx('flex items-center gap-2 font-semibold text-md', bad ? 'text-amber' : 'text-mint')}>
          <Icon name={bad ? 'wifi-off' : 'radio-tower'} />
          {cut
            ? t('Emisión interrumpida')
            : of.rehearsal
              ? t('Ensayando')
              : link
                ? t(link.title)
                : t('En directo')}
        </p>
        <p class="display text-d4 tabular-nums">{clock(of.elapsed)}</p>
        {link && !cut && <p class="text-paper-2">{t(link.detail)}</p>}
      </div>
      <dl>
        {metrics && (
          <>
            <Fact label={t('Se envía')}>{`${figure(metrics.kbps / 1000, 1)} Mb/s`}</Fact>
            <Fact label={t('Imágenes por segundo')}>{figure(metrics.fps)}</Fact>
            <Fact
              label={t('Imágenes perdidas')}
              tone={metrics.dropped || metrics.invalid ? 'warn' : undefined}
            >
              {figure(metrics.dropped + metrics.invalid)}
            </Fact>
            {!!metrics.retries && <Fact label={t('Reintentos')}>{figure(metrics.retries)}</Fact>}
          </>
        )}
        {!!of.cuts && <Fact label={t('Cortes')}>{figure(of.cuts)}</Fact>}
      </dl>
      {metrics?.why && <p class="text-amber text-sm">{t('Se pierden imágenes porque ~.', metrics.why)}</p>}
      <div class="flex flex-wrap gap-2">
        {cut && (
          <Button kind="primary" onClick={() => ask('stream.start')}>
            {t('Reanudar')}
          </Button>
        )}
        <Button kind={cut ? 'plain' : 'primary'} icon="circle-stop" onClick={() => ask('stream.stop')}>
          {stop}
        </Button>
        {of.rehearsal && !cut && (
          <Button kind="quiet" onClick={() => ask('stream.cut')}>
            {t('Simular un corte')}
          </Button>
        )}
        {/* A real publisher stops when the page is left: only a rehearsal can be watched from the cockpit. */}
        {of.rehearsal && (
          <Button kind="quiet" onClick={() => ask('menu')}>
            {t('Ver la cabina')}
          </Button>
        )}
      </div>
      <p class="text-paper-2 text-sm">
        {of.rehearsal
          ? t('El ensayo sigue aunque salgas de aquí.')
          : t('Si sales de esta pantalla, la emisión se para.')}
      </p>
    </div>
  )
}

/** Settings → Broadcast: the live video over RTMP. */
export default function Stream() {
  const of = useSlice('stream')
  const open = useSlice('deck')?.capture?.on
  if (!of) return null
  const { source } = slice('flight').value
  const hdmi = source === 'elrs' || source === 'mavlink'
  const onAir = of.step === 'live' || of.step === 'interrupted' || of.step === 'confirm'
  return (
    <section id="stream" class="flex flex-wrap items-start gap-8 pt-6 compact:gap-5 compact:pt-4">
      <div class="min-w-0 flex-[999_1_360px]">
        <div class="cut cut-16 relative aspect-[16/9] bg-plate">
          {of.video ? (
            <Video channel={MAIN} />
          ) : (
            <div class="absolute inset-0 grid content-center justify-items-center gap-2 p-6 text-center">
              <Icon name="scan-eye" size={32} class="text-paper-3" />
              <p class="font-medium">{t('No hay imagen que emitir')}</p>
              <p class="max-w-prose text-paper-2 text-sm">
                {hdmi
                  ? open
                    ? t('La capturadora está abierta, pero no llega imagen.')
                    : t('Este enlace no trae imagen. Abre una capturadora HDMI en Conexión.')
                  : t('Conecta tu dron o abre el simulador.')}
              </p>
            </div>
          )}
        </div>
        <Route of={of} />
      </div>
      <div class="min-w-0 max-w-120 flex-[1_1_300px]">
        {of.flying && !of.rehearsal && (
          <div class="pb-4">
            <Note tone="warn" title={t('En vuelo no se emite')}>
              {t('Aterriza para empezar a emitir.')}
            </Note>
          </div>
        )}
        {onAir ? (
          <OnAir of={of} />
        ) : of.step === 'finished' ? (
          <div class="grid justify-items-start gap-3">
            <h2 class="display text-d2">{of.rehearsal ? t('Ensayo terminado') : t('Emisión terminada')}</h2>
            {!!of.elapsed && <p class="text-paper-2">{t('Ha durado ~.', clock(of.elapsed))}</p>}
            <Button kind="primary" onClick={() => ask('stream.edit')}>
              {t('Preparar otra')}
            </Button>
          </div>
        ) : (
          <Form of={of} />
        )}
      </div>
      {of.step === 'confirm' && (
        <Dialog
          title={of.rehearsal ? t('¿Parar el ensayo?') : t('¿Parar la emisión?')}
          actions={
            <>
              <Button kind="primary" autofocus onClick={() => ask('stream.confirm', { end: false })}>
                {of.rehearsal ? t('Seguir ensayando') : t('Seguir emitiendo')}
              </Button>
              <Button kind="danger" onClick={() => ask('stream.confirm', { end: true })}>
                {of.rehearsal ? t('Parar el ensayo') : t('Parar la emisión')}
              </Button>
            </>
          }
        >
          <p>
            {t('Lleva ~ en marcha. Para volver habrá que preparar los datos otra vez.', clock(of.elapsed))}
          </p>
        </Dialog>
      )}
    </section>
  )
}
