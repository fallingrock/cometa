import { ask, slice, useSlice } from '../bridge/client'
import { Button, Switch } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Fact, Row, Section } from '../kit/layout'
import { cx } from '../lib/format'
import { t } from '../lib/t'
import { Split } from './parts'
import { Toggle } from './Setting'
import type { VideoSetup } from './types'

/** Each part of the viewer as it looks there, in a few lines. */
const GLYPHS: Record<string, string> = {
  heading: 'M2 6v6M10 8v4M18 8v4M28 3v14M38 8v4M46 8v4M54 6v6',
  horizon: 'M2 10h16l4 5 6-5 6 5 4-5h16',
  speed: 'M16 2v16M16 4h6M16 10h10M16 16h6M32 7h14v6H32z',
  height: 'M40 2v16M40 4h-6M40 10H30M40 16h-6M10 7h14v6H10z',
  battery: 'M12 5h28v10H12zM40 8h4v4h-4M16 8v4M21 8v4M26 8v4M31 8v4',
  summary: 'M6 10h10M23 10h10M40 10h10',
  link: 'M20 17v-4M26 17V9M32 17V5M38 17V2',
  map: 'M14 2h28v16H14zM19 14l7-5 5 2 6-6',
}

/** The viewer to scale: each part where it shows, and touching it takes it out or puts it back. */
function Viewer({ video, shown }: { video: VideoSetup; shown: boolean }) {
  return (
    <figure class="grid gap-3">
      <figcaption class="flex items-baseline justify-between gap-4">
        <span class="font-semibold text-md">{t('El visor a pantalla completa')}</span>
        <span class="text-paper-3 text-sm tabular-nums">F8</span>
      </figcaption>
      <div class="cut cut-16 edge aspect-16/9 w-full bg-plate">
        <svg class="size-full" viewBox="0 0 160 90" preserveAspectRatio="none" aria-hidden="true">
          <path
            d="M0 58L26 50L44 56L70 40L92 54L116 46L160 60"
            class="stroke-line-2"
            fill="none"
            vector-effect="non-scaling-stroke"
          />
        </svg>
        <div class="absolute inset-2">
          {video.parts.map((part) => (
            <button
              key={part.id}
              type="button"
              aria-pressed={part.on}
              onClick={() => ask('video.part', { part: part.id, on: !part.on })}
              class={cx(
                'cut cut-6 absolute flex min-h-13 min-w-22 flex-col items-center justify-center gap-1 px-2 transition-colors hover:bg-plate-3 focus-visible:bg-plate-3',
                part.on ? 'text-paper' : 'border border-line-2 border-dashed text-paper-3',
              )}
              style={{
                left: `${part.x * 100}%`,
                top: `${part.y * 100}%`,
                transform: `translate(${-part.x * 100}%, ${-part.y * 100}%)`,
              }}
            >
              <svg
                class={cx('h-5 w-14 fill-none stroke-current', !part.on && 'opacity-40')}
                viewBox="0 0 56 20"
                stroke-width="1.6"
                aria-hidden="true"
              >
                <path d={GLYPHS[part.id]} />
              </svg>
              <span class={cx('whitespace-nowrap text-sm', !part.on && 'line-through')}>{part.name}</span>
            </button>
          ))}
        </div>
      </div>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <p class="min-w-60 flex-1 text-paper-2 text-sm">
          {shown
            ? t('Toca una pieza para quitarla o ponerla.')
            : t('Ahora no se ve ninguna: «Datos sobre el vídeo» está apagado.')}
        </p>
        <Button
          kind="primary"
          icon="maximize"
          disabled={!video.viewer.can}
          onClick={() => ask('video.viewer')}
        >
          {video.viewer.label}
        </Button>
      </div>
      {video.viewer.why && <p class="text-right text-paper-3 text-sm">{video.viewer.why}</p>}
    </figure>
  )
}

export default function Video() {
  const video = useSlice('video_setup')
  const settings = useSlice('settings')
  if (!video || !settings) return null
  const { drops } = video
  const { source } = slice('flight').value
  const bare = source === 'elrs' || source === 'mavlink'
  return (
    <Split moment={<Viewer video={video} shown={settings.values.hud} />}>
      <Section title={t('En la cabina')}>
        <Toggle
          of="hud"
          title={t('Datos sobre el vídeo')}
          detail={t('El horizonte, el minimapa y las piezas del visor (tecla H). Los avisos se ven siempre.')}
        />
        <Toggle
          of="video_fill"
          title={t('Vídeo a toda la pantalla')}
          detail={t('Recorta los bordes en vez de dejar franjas.')}
        />
        <Toggle
          of="fast_render"
          title={t('Dibujado rápido')}
          detail={t('Gasta menos batería, pero el vídeo se ve pixelado.')}
        />
      </Section>
      <Section title={t('Grabación')}>
        <Row
          id="dual"
          title={t('Grabar en pareja')}
          detail={t('Un MP4 limpio, otro con los datos y una pista de datos. Con HDMI se graba siempre así.')}
        >
          <Switch
            label={t('Grabar en pareja')}
            on={video.dual}
            onChange={(on) => ask('video.dual', { on })}
          />
        </Row>
      </Section>
      <details id="video_more" class="group pt-6">
        <summary class="flex h-11 cursor-default list-none items-center gap-2 font-medium text-paper-2 hover:text-paper">
          <Icon name="chevron-right" size={18} class="transition-transform group-open:rotate-90" />
          {t('Más opciones')}
        </summary>
        {bare && (
          <p class="pb-2 text-amber text-sm">
            {t('Con este enlace no hay registro de red, grabación del dron ni CSV.')}
          </p>
        )}
        <Toggle
          of="capture_link"
          title={t('Registrar el tráfico de red')}
          detail={t('Todo lo que va y viene del dron, en un archivo pcap.')}
          disabled={bare}
        />
        <Row
          id="csv"
          title={t('Telemetría en CSV')}
          detail={t('Cinco filas por segundo, para revisar el vuelo fuera.')}
        >
          <Switch
            label={t('Telemetría en CSV')}
            on={video.csv}
            disabled={bare}
            onChange={(on) => ask('video.csv', { on })}
          />
        </Row>
        {drops && (
          <div class="pt-4">
            <h3 class="font-semibold">{t('Vídeo descartado en esta sesión')}</h3>
            <dl>
              <Fact label={t('En la grabación')} tone={drops.original ? 'warn' : undefined}>
                {drops.original}
              </Fact>
              <Fact label={t('En la cola')} tone={drops.queue ? 'warn' : undefined}>
                {drops.queue}
              </Fact>
              <Fact label={t('Esperando una imagen completa')}>{drops.waiting}</Fact>
              <Fact label={t('Sustituido antes de verse')}>{drops.replaced}</Fact>
            </dl>
          </div>
        )}
      </details>
    </Split>
  )
}
