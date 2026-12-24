import { useState } from 'preact/hooks'
import { ask } from '../bridge/client'
import { Boxes } from '../cockpit/Stage'
import { Button } from '../kit/controls'
import type { IconName } from '../kit/Icon'
import { Fact, Note } from '../kit/layout'
import { Progress } from '../kit/lists'
import { Sure } from '../kit/overlay'
import { bytes, cx, figure } from '../lib/format'
import { t } from '../lib/t'
import type { Card, Models, Speed, Weight, Work } from './types'

/** The picture of the model, with what it found in it once it has been tried. */
function Picture({ card }: { card: Card }) {
  const [ratio, setRatio] = useState(16 / 9)
  const result = card.result?.picture ? card.result : null
  const source = result?.picture ?? card.example
  if (!source) return null
  return (
    <figure class="grid gap-2">
      <div class="flex justify-center bg-plate">
        <div class="relative" style={{ aspectRatio: ratio, width: `min(100%, calc(36vh * ${ratio}))` }}>
          <img
            src={source}
            alt={t('Imagen en la que se prueba ~', card.title)}
            class="block h-full w-full object-contain"
            onLoad={(event) => {
              const { naturalWidth: w, naturalHeight: h } = event.currentTarget
              if (h) setRatio(w / h)
            }}
          />
          <Boxes boxes={(result?.boxes ?? []).map((box) => ({ ...box, tone: 'ok' }))} />
        </div>
      </div>
      <figcaption class="text-paper-3 text-sm">{caption(card)}</figcaption>
    </figure>
  )
}

function caption(card: Card): string {
  const result = card.result?.picture ? card.result : null
  if (!result) return t('Imagen de ejemplo. Lo que encuentra se ve al probarlo en este ordenador.')
  if (result.top?.length) return t('Propuestas para el centro de la foto. Revísalas.')
  const found = result.boxes?.length ?? 0
  if (result.green != null)
    return t('~ copas candidatas sin revisar. Verdor mínimo: ~.', found, figure(result.green, 1))
  return found ? t('Cajas que dibuja este modelo: ~', found) : t('En esta imagen no encuentra nada.')
}

/** The three best guesses of a photo classifier. */
function Guesses({ top }: { top: { label: string; percent: number }[] }) {
  return (
    <ol class="grid gap-3">
      {top.map((one, i) => (
        <li key={one.label} class="grid gap-1">
          <p class={cx('flex justify-between gap-4', i ? 'text-paper-2' : 'font-semibold text-md')}>
            <span class="min-w-0 truncate">{one.label}</span>
            <span class="tabular-nums">{figure(one.percent, 1)} %</span>
          </p>
          <span class="h-1 bg-line">
            <span
              class={cx('block h-full', i ? 'bg-paper-3' : 'bg-paper')}
              style={{ width: `${Math.min(100, one.percent)}%` }}
            />
          </span>
        </li>
      ))}
    </ol>
  )
}

function verdict(speed: Speed): [string, string] {
  if (speed.profile === 'live') return [t('Sigue el vídeo en directo'), 'text-mint']
  if (speed.profile === 'occasional') return [t('Va lento para el directo'), 'text-amber']
  return [t('Para fotos, no para el directo'), 'text-ice']
}

/** How fast it really is on this computer. */
function Measured({ speed }: { speed: Speed | null }) {
  if (!speed) return <p class="text-paper-2">{t('Sin medir en este ordenador.')}</p>
  const [words, tone] = verdict(speed)
  return (
    <div class="grid gap-0.5">
      <p class="flex flex-wrap items-baseline gap-x-3">
        <span class="display text-d3">{figure(speed.ms)} ms</span>
        <span class="text-paper-2">{t('por imagen')}</span>
      </p>
      <p class={cx('font-medium', tone)}>{words}</p>
      <p class="text-paper-3 text-sm">
        {speed.clip
          ? t('~ pasadas sobre el vídeo de ejemplo, con ~.', speed.samples, speed.provider)
          : t('~ pasadas sobre una imagen, con ~.', speed.samples, speed.provider)}{' '}
        {t('Casi todas en menos de ~ ms.', figure(speed.p95))}
        {speed.late > 0 && ` ${t('~ tardaron más de medio segundo.', speed.late)}`}
      </p>
    </div>
  )
}

function state(w: Weight): string {
  if (w.damaged) return t('Dañada')
  if (w.active) return t('Elegida')
  return w.installed ? t('Descargada') : ''
}

/** One row for each size of the model: pick one. */
function Weights({
  rows,
  picked,
  onPick,
}: {
  rows: Weight[]
  picked: string
  onPick: (key: string) => void
}) {
  return (
    <fieldset>
      <legend class="mb-1 font-semibold text-md">{t('Variantes')}</legend>
      <p class="pb-2 text-paper-2 text-sm">{t('Las más grandes suelen acertar más y van más lentas.')}</p>
      <div class="grid grid-cols-[1fr_auto] border-line border-t">
        {rows.map((w) => {
          const here = w.key === picked
          return (
            <label
              key={w.key}
              class={cx(
                'col-span-2 grid min-h-12 cursor-pointer grid-cols-subgrid items-center gap-x-4 border-line border-b px-3 py-1.5 has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-flare',
                here ? 'bg-plate-3' : 'hover:bg-plate-2',
              )}
            >
              <input
                type="radio"
                name="weight"
                class="sr-only"
                checked={here}
                onChange={() => onPick(w.key)}
              />
              <span class="flex min-w-0 items-center gap-3">
                <span
                  class={cx(
                    'size-3 shrink-0 rotate-45 border-2',
                    here ? 'border-paper bg-paper' : 'border-line-2',
                  )}
                />
                <span class="min-w-0">
                  <span class="flex flex-wrap items-baseline gap-x-2">
                    <span class="font-medium">{w.name}</span>
                    <span
                      class={cx('text-sm', w.damaged ? 'text-red' : w.active ? 'text-mint' : 'text-paper-2')}
                    >
                      {state(w)}
                    </span>
                  </span>
                  {w.advice && <span class="block text-paper-3 text-sm">{w.advice}</span>}
                </span>
              </span>
              <span class="text-right text-paper-2 tabular-nums">{bytes(w.size)}</span>
            </label>
          )
        })}
      </div>
    </fieldset>
  )
}

function job(work: Work): { label: string; detail: string } {
  if (work.kind === 'gpu' && !work.of) return { label: t('Probando la tarjeta gráfica'), detail: '' }
  switch (work.kind) {
    case 'gpu':
    case 'download':
      return { label: t('Descargando'), detail: work.of ? `${bytes(work.done)} / ${bytes(work.of)}` : '' }
    case 'verify':
      return {
        label: t('Comprobando el archivo'),
        detail: work.of ? `${bytes(work.done)} / ${bytes(work.of)}` : '',
      }
    case 'measure':
      return { label: t('Midiendo la velocidad'), detail: `${work.done} / ${work.of}` }
    case 'import':
      return { label: t('Comprobando e importando'), detail: '' }
    default:
      return { label: t('Cambiando los archivos'), detail: '' }
  }
}

/** A job under way, with how far it has got. */
export function Working({ work }: { work: Work }) {
  return (
    <div class="flex flex-wrap items-center gap-x-4 gap-y-1">
      <div class="min-w-56 flex-1">
        <Progress {...job(work)} value={work.value} />
      </div>
      {work.cancel && <Button onClick={() => ask('models.cancel')}>{t('Cancelar')}</Button>}
    </div>
  )
}

interface Action {
  label: string
  icon?: IconName
  run: () => void
  /** Changes files or measures: not while busy or with an aircraft connected. */
  touches: boolean
}

/** The one thing to do with the chosen variant. */
function main(card: Card, w: Weight | undefined): Action | null {
  const { id } = card
  const photo: Action = {
    label: t('Probar con una foto'),
    icon: 'image',
    run: () => ask('models.photo', { id }),
    touches: true,
  }
  const use: Action = card.watching
    ? {
        label: t('Ver en directo'),
        icon: 'scan-eye',
        run: () => ask('vision.tab', { tab: 'live' }),
        touches: false,
      }
    : { label: t('Usar'), icon: 'check', run: () => ask('vision.use', { id }), touches: false }
  const ready = card.video ? use : photo
  if (card.file != null) {
    if (card.state === 'ready') return ready
    return {
      label: t('Importar el archivo'),
      icon: 'upload',
      run: () => ask('models.import', { id }),
      touches: true,
    }
  }
  if (!w) return null
  const args = { id, key: w.key }
  const download = () => ask('models.download', args)
  if (!w.installed)
    return { label: t('Descargar · ~', bytes(w.size)), icon: 'download', run: download, touches: true }
  if (w.damaged || (w.active && card.state === 'damaged'))
    return { label: t('Descargar de nuevo'), icon: 'download', run: download, touches: true }
  if (!w.active)
    return {
      label: t('Usar esta variante'),
      icon: 'check',
      run: () => ask('models.activate', args),
      touches: true,
    }
  return ready
}

export function ModelCard({ card, models, back }: { card: Card; models: Models; back?: () => void }) {
  const active = card.weights.find((w) => w.active)
  const [picked, setPicked] = useState<string>()
  const w = card.weights.find((one) => one.key === picked) ?? active ?? card.weights[0]
  const [removing, setRemoving] = useState(false)
  const { work, blocked } = models
  const mine = work?.id === card.id || work?.id === ''
  const locked = !!blocked || !!work
  const primary = main(card, w)
  const ready = card.state === 'ready' && (!w || card.file != null || w.active)
  const top = card.result?.top

  return (
    <section aria-label={card.title} class="@container flex min-w-0 flex-1 flex-col">
      <div class="min-h-0 flex-1 overflow-y-auto">
        <div class="grid content-start gap-6 px-8 py-6 compact:gap-4 compact:px-5 compact:py-4">
          <header class="flex items-start gap-3">
            {back && (
              <Button
                kind="quiet"
                icon="arrow-left"
                label={t('Volver a la lista')}
                autofocus
                onClick={back}
              />
            )}
            <div class="min-w-0">
              <h2 class="display text-d2">{card.title}</h2>
              <p class="truncate text-paper-2 text-sm">{card.name}</p>
            </div>
          </header>
          {blocked && (
            <Note tone="warn" title={blocked}>
              {t('Puedes seguir eligiendo entre los que ya tienes en En directo.')}
            </Note>
          )}
          {models.warning && <Note tone="warn" title={models.warning} />}
          {card.state === 'damaged' && (
            <Note tone="danger" title={t('El archivo está dañado o no es el publicado')}>
              {card.file != null ? t('Vuelve a importarlo.') : t('Descárgalo de nuevo.')}
            </Note>
          )}
          {card.result?.error && (
            <Note tone="danger" title={t('No se pudo probar el modelo')}>
              {card.result.error}
            </Note>
          )}
          <div class="grid items-start gap-6 compact:gap-4 @min-[720px]:grid-cols-[minmax(0,7fr)_minmax(0,5fr)] @min-[960px]:gap-8">
            <div class="grid min-w-0 gap-4">
              <Picture card={card} />
              {!!top?.length && <Guesses top={top} />}
              <div class="grid max-w-prose gap-1">
                <p>{card.good}</p>
                <p class="text-paper-2">{card.bad}</p>
              </div>
              <Measured speed={card.speed} />
            </div>
            <div class="grid min-w-0 gap-6 compact:gap-4">
              {card.weights.length > 1 && w && (
                <Weights rows={card.weights} picked={w.key} onPick={setPicked} />
              )}
              <dl class="border-line border-t">
                <Fact label={t('Reconoce')}>
                  {card.classes.join(', ')}
                  {card.more > 0 && ` ${t('y ~ más', card.more)}`}
                </Fact>
                {card.weights.length < 2 && <Fact label={t('Tamaño')}>{bytes(w?.size ?? card.size)}</Fact>}
                <Fact label={t('Licencia')}>{card.license}</Fact>
                <Fact label={t('Sale de')}>{card.publisher ?? card.file}</Fact>
              </dl>
              <div class="flex flex-wrap gap-1">
                {card.state !== 'missing' && (
                  <Button
                    kind="quiet"
                    icon="shield-check"
                    disabled={locked}
                    onClick={() => ask('models.verify', { id: card.id })}
                  >
                    {t('Comprobar el archivo')}
                  </Button>
                )}
                {card.publisher != null && w?.installed && w.active && (
                  <Button
                    kind="quiet"
                    icon="refresh-cw"
                    disabled={locked}
                    onClick={() => ask('models.download', { id: card.id, key: w.key })}
                  >
                    {w.update ? t('Actualizar') : t('Buscar actualización')}
                  </Button>
                )}
                {w?.installed && (
                  <Button kind="quiet" icon="trash-2" disabled={locked} onClick={() => setRemoving(true)}>
                    {t('Quitar')}
                  </Button>
                )}
                {card.publisher != null && (
                  <Button
                    kind="quiet"
                    icon="external-link"
                    onClick={() => ask('models.page', { id: card.id })}
                  >
                    {t('Página del autor')}
                  </Button>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>
      <footer class="shrink-0 border-line border-t px-8 py-4 compact:px-5 compact:py-3">
        {work && mine ? (
          <Working work={work} />
        ) : (
          <div class="flex flex-wrap items-center gap-2">
            {primary && (
              <Button
                kind="primary"
                icon={primary.icon}
                disabled={primary.touches && locked}
                onClick={primary.run}
              >
                {primary.label}
              </Button>
            )}
            {ready && card.video && (
              <Button icon="image" disabled={locked} onClick={() => ask('models.photo', { id: card.id })}>
                {t('Probar con una foto')}
              </Button>
            )}
            {ready && card.example != null && (
              <Button icon="gauge" disabled={locked} onClick={() => ask('models.measure', { id: card.id })}>
                {t('Medir la velocidad')}
              </Button>
            )}
            {work && <p class="text-paper-2 text-sm">{t('Ocupado con otro modelo.')}</p>}
          </div>
        )}
      </footer>
      {removing && w && (
        <Sure
          title={t('¿Quitar ~?', `${card.title} ${card.weights.length > 1 ? w.name : ''}`.trim())}
          yes={t('Quitar el modelo')}
          onYes={() => ask('models.remove', { id: card.id, key: w.key })}
          onClose={() => setRemoving(false)}
        >
          <p>{t('Se borra el archivo de este ordenador. Puedes descargarlo de nuevo cuando quieras.')}</p>
        </Sure>
      )}
    </section>
  )
}
