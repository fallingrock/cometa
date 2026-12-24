import type { ComponentChildren } from 'preact'
import { ask, slice } from '../bridge/client'
import { MAIN } from '../bridge/video'
import { Boxes, Video } from '../cockpit/Stage'
import { Button, Slider, Switch } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Empty, FILL, TEXT } from '../kit/layout'
import { Num } from '../kit/Num'
import { bytes, cx, figure } from '../lib/format'
import { t } from '../lib/t'
import { Working } from './Card'
import type { Engine, Graphics, Vision } from './types'

const showModel = (id: string) => {
  ask('models.show', { id })
  ask('vision.tab', { tab: 'models' })
}

/** The recorded clips are a part of the simulator: enter it and change camera. */
async function examples() {
  await ask('connect.family', { to: 'sim' })
  if (!slice('practice').value) await ask('connect.go')
  await ask('sim.clips')
  await ask('page', { to: 'vision' })
}

/** The picture, or what is missing to have one. */
function Picture({ vision }: { vision: Vision }) {
  const live = slice('picture').value.live
  const { recommended } = vision
  if (vision.state === 'needs_model')
    return (
      <Blank>
        <Empty
          icon="scan-eye"
          title={t('Falta un modelo')}
          action={
            recommended && (
              <Button kind="primary" icon="box" onClick={() => showModel(recommended.id)}>
                {t('Ver el modelo recomendado')}
              </Button>
            )
          }
        >
          {vision.others
            ? t('Ninguno de tus modelos busca esto. Descarga uno que lo haga.')
            : t('Cometa no trae modelos. Descarga uno una vez y analiza sin conexión.')}
        </Empty>
      </Blank>
    )
  if (!live)
    return (
      <Blank>
        <Empty
          icon="video"
          title={t('Sin vídeo')}
          action={
            <div class="flex flex-wrap gap-2">
              <Button onClick={() => ask('page', { to: 'connect' })}>{t('Ir a Conexión')}</Button>
              {vision.examples && (
                <Button kind="quiet" onClick={examples}>
                  {t('Ver ejemplos en el simulador')}
                </Button>
              )}
            </div>
          }
        >
          {t('Las cajas salen sobre el vídeo del dron o de la capturadora HDMI.')}
        </Empty>
      </Blank>
    )
  return (
    <Video channel={MAIN}>
      <Boxes boxes={slice('boxes').value} />
    </Video>
  )
}

const Blank = ({ children }: { children: ComponentChildren }) => (
  <div class="absolute inset-0 overflow-y-auto px-8 compact:px-5">{children}</div>
)

/** Under the picture: how it is going, what is in it now and how often it looks. */
function Now({ vision }: { vision: Vision }) {
  const { seen, rate } = vision
  const looking = vision.state === 'live'
  // Three kinds or more do not fit in one line of big figures: two short lines then.
  const dense = seen.length > 2
  return (
    <div class="flex h-24 shrink-0 items-center gap-6 border-line border-t px-6 compact:h-20 compact:gap-4 compact:px-4">
      {looking && seen.length > 0 ? (
        <ul
          class={cx(
            'flex min-w-0 flex-1 items-center gap-x-7 compact:gap-x-5',
            dense && 'max-h-full flex-wrap content-center overflow-y-auto',
          )}
        >
          {seen.map((one) => (
            <li key={one.label} class="flex items-center gap-2.5">
              <Num
                value={String(one.count)}
                class={cx(
                  'display min-w-[1.01em] justify-end',
                  dense ? 'text-d2' : 'text-d4 compact:text-d3',
                )}
              />
              <span class="grid">
                <span class="flex items-center gap-2 font-medium">
                  <span class={cx('size-2 rotate-45', FILL[one.tone])} />
                  {/* The models name their classes in lower case. */}
                  <span class="inline-block first-letter:uppercase">{one.label}</span>
                </span>
                {!dense && (
                  <span class="text-paper-2 text-sm tabular-nums">
                    {one.sure ? t('Confirmado, ~ %', one.conf) : t('Sin confirmar, ~ %', one.conf)}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ul>
      ) : (
        <div class="min-w-0 flex-1" role="status">
          <p class={cx('font-medium', TEXT[vision.tone])}>{vision.words}</p>
          <p class="line-clamp-2 text-paper-2 text-sm">
            {looking ? t('No ve nada de lo que busca.') : detail(vision)}
          </p>
        </div>
      )}
      {looking && (
        <p class="shrink-0 border-line border-l pl-5 text-right compact:pl-3">
          <Num value={figure(rate)} class="display text-d2" />
          <span class="block text-paper-2 text-sm">{t('imágenes por segundo')}</span>
          {vision.late > 0 && (
            <span class="block text-amber text-sm">{t('~ llegaron tarde', vision.late)}</span>
          )}
        </p>
      )}
    </div>
  )
}

function detail(vision: Vision): string {
  switch (vision.state) {
    case 'off':
      return t('Enciéndela para buscar en el vídeo.')
    case 'error':
      return vision.problem || t('Cometa lo intenta de nuevo en unos segundos.')
    case 'no_video':
      return t('Empieza a analizar en cuanto llegue la imagen.')
    case 'starting':
      return t('La primera vez tarda unos segundos.')
    default:
      return ''
  }
}

const Heading = ({ children }: { children: ComponentChildren }) => (
  <h2 class="mb-1 font-semibold text-md">{children}</h2>
)

/** What to look for: three diamonds, and when to use the chosen one. */
function Modes({ vision }: { vision: Vision }) {
  return (
    <fieldset>
      <legend class="mb-1 font-semibold text-md">{t('Qué buscar')}</legend>
      {vision.modes.map((mode) => {
        const here = mode.id === vision.mode
        return (
          <label
            key={mode.id}
            class="flex min-h-11 items-start gap-3 py-2.5 has-focus-visible:outline-2 has-focus-visible:outline-flare"
          >
            <input
              type="radio"
              name="mode"
              class="sr-only"
              checked={here}
              onChange={() => ask('vision.mode', { mode: mode.id })}
            />
            <span
              class={cx(
                'mt-1.5 size-3 shrink-0 rotate-45 border-2',
                here ? 'border-paper bg-paper' : 'border-line-2',
              )}
            />
            <span class="min-w-0">
              <span class={cx('block font-medium', !here && 'text-paper-2')}>{mode.label}</span>
              {here && <span class="block text-paper-2 text-sm">{mode.hint}</span>}
            </span>
          </label>
        )
      })}
    </fieldset>
  )
}

function engine(one: Engine, on: boolean): string {
  if (one.state === 'error') return one.detail
  if (one.state === 'loading') return t('Cargando…')
  if (one.state === 'ready') return one.detail
  return on && one.on ? t('Cargando…') : t('En este ordenador')
}

function InUse({ vision }: { vision: Vision }) {
  const running = vision.models.filter((one) => one.on).length
  const several = vision.models.length > 1
  if (!vision.models.length) return null
  return (
    <section>
      <Heading>{several ? t('Modelos en uso') : t('Modelo en uso')}</Heading>
      <ul>
        {vision.models.map((one) => (
          <li key={one.id} class="flex min-h-11 items-center gap-3 py-1">
            <span class="min-w-0 flex-1">
              <span class={cx('block truncate', !one.on && 'text-paper-2')}>{one.name}</span>
              <span class={cx('block truncate text-sm', one.state === 'error' ? 'text-red' : 'text-paper-3')}>
                {engine(one, vision.on)}
              </span>
            </span>
            {several && (
              <Switch
                label={one.name}
                on={one.on}
                onChange={(on) => ask('vision.model', { id: one.id, on })}
              />
            )}
          </li>
        ))}
      </ul>
      {running > 1 && (
        <p class="text-paper-2 text-sm">{t('Con varios a la vez, cada uno analiza menos imágenes.')}</p>
      )}
      {vision.hidden.length > 0 && (
        <p class="pt-1 text-paper-3 text-sm">
          {t('En este modo no se muestran: ~', vision.hidden.join(', '))}
        </p>
      )}
    </section>
  )
}

/** Cometa comes with the engine of the processor. The one of the graphics card is apart. */
function GraphicsCard({ gpu }: { gpu: Graphics }) {
  const { state, work, blocked } = gpu
  const on = state === 'on'
  if (work)
    return (
      <GraphicsSection>
        <Working work={work} />
      </GraphicsSection>
    )
  if (state === 'restart')
    return (
      <GraphicsSection says={t('El cambio se nota al volver a abrir Cometa.')}>
        {gpu.restarts && (
          <Button icon="refresh-cw" onClick={() => ask('system.restart')}>
            {t('Reiniciar ahora')}
          </Button>
        )}
      </GraphicsSection>
    )
  return (
    <GraphicsSection
      says={
        on
          ? t('Lista para la visión. Pruébala en el simulador antes de volar.')
          : t('La visión usa el procesador. Con la tarjeta gráfica suele ir más rápida.')
      }
    >
      <Button
        icon={on ? 'trash-2' : 'download'}
        disabled={gpu.busy || !!blocked}
        onClick={() => ask('models.gpu', { on: !on })}
      >
        {on ? t('Quitar') : t('Descargar · ~', bytes(gpu.size))}
      </Button>
      {blocked && <p class="pt-2 text-paper-3 text-sm">{blocked}</p>}
      {!blocked && !on && (
        <div class="flex items-center gap-2 pt-2">
          <p class="min-w-0 flex-1 text-paper-3 text-sm">
            {t('Es una pieza de Microsoft con su propia licencia. Cometa la prueba antes de usarla.')}
          </p>
          <Button
            kind="quiet"
            icon="external-link"
            label={t('Licencia')}
            onClick={() => ask('models.gpu_license')}
          />
        </div>
      )}
    </GraphicsSection>
  )
}

const GraphicsSection = ({ says, children }: { says?: string; children: ComponentChildren }) => (
  <section>
    <Heading>{t('Tarjeta gráfica')}</Heading>
    {says && <p class="pb-2 text-paper-2 text-sm">{says}</p>}
    {children}
  </section>
)

const Toggle = ({
  label,
  detail,
  on,
  onChange,
}: {
  label: string
  detail?: string
  on: boolean
  onChange: (on: boolean) => void
}) => (
  <div class="flex min-h-11 items-center gap-3">
    <span class="min-w-0 flex-1">
      <span class="block">{label}</span>
      {detail && <span class="block text-amber text-sm">{detail}</span>}
    </span>
    <Switch label={label} on={on} onChange={onChange} />
  </div>
)

function Controls({ vision }: { vision: Vision }) {
  const { mark } = vision
  return (
    <aside class="flex w-85 shrink-0 flex-col border-line border-l compact:w-75 tight:w-full tight:border-l-0">
      <div class="min-h-0 flex-1 overflow-y-auto px-5 tight:flex-none">
        <div class="flex items-center gap-3 border-line border-b py-4 compact:py-3">
          <span class="min-w-0 flex-1">
            <span class="block font-semibold text-md">
              {vision.on ? t('Visión encendida') : t('Visión apagada')}
            </span>
            <span class="block text-paper-2 text-sm">
              {t('Analiza el vídeo aquí, sin enviarlo a nadie. Puede equivocarse.')}
            </span>
          </span>
          <Switch label={t('Visión')} on={vision.on} onChange={(on) => ask('vision.set', { on })} />
        </div>
        <div class="grid grid-cols-1 gap-5 py-4 compact:gap-4 compact:py-3">
          <Modes vision={vision} />
          <section>
            <Heading>{t('Confianza mínima')}</Heading>
            <Slider
              label={t('Confianza mínima')}
              min={0.05}
              max={0.95}
              step={0.05}
              value={vision.confidence}
              format={(value) => `${Math.round(value * 100)} %`}
              onChange={(value) => ask('vision.confidence', { value })}
            />
            <p class="text-paper-3 text-sm">{t('Más baja: más cajas y más errores.')}</p>
          </section>
          <InUse vision={vision} />
          {vision.gpu && vision.models.length > 0 && <GraphicsCard gpu={vision.gpu} />}
          <section>
            <Heading>{t('Al ver algo')}</Heading>
            <Toggle
              label={t('Aviso sonoro')}
              detail={vision.muted ? t('Los sonidos están apagados en Ajustes') : undefined}
              on={vision.sound}
              onChange={(on) => ask('vision.sound', { on })}
            />
            <Toggle
              label={t('Vibrar el mando')}
              on={vision.vibration}
              onChange={(on) => ask('vision.vibration', { on })}
            />
          </section>
        </div>
      </div>
      <div class="foot relative shrink-0 border-line border-t px-5 py-4 compact:py-3">
        <Button
          kind={vision.state === 'needs_model' || !mark.can ? 'plain' : 'primary'}
          icon="flag"
          class="w-full"
          disabled={!mark.can}
          onClick={() => ask('vision.mark')}
        >
          {mark.label}
        </Button>
        {mark.why && (
          <p class="flex items-center gap-2 pt-2 text-paper-3 text-sm">
            <Icon name="info" size={16} />
            {mark.why}
          </p>
        )}
      </div>
    </aside>
  )
}

export function Live({ vision }: { vision: Vision }) {
  // Without a picture, the picture's own place already says why.
  const picture = vision.state !== 'needs_model' && slice('picture').value.live
  return (
    <div class="flex h-full tight:flex-col tight:overflow-y-auto">
      <section class="flex min-w-0 flex-1 flex-col tight:flex-none">
        <div class="relative min-h-0 flex-1 bg-plate tight:aspect-16/9 tight:flex-none">
          <Picture vision={vision} />
        </div>
        {picture && <Now vision={vision} />}
      </section>
      <Controls vision={vision} />
    </div>
  )
}
