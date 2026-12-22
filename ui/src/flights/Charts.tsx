import { useEffect, useMemo, useState } from 'preact/hooks'
import { Chart, type Point } from '../kit/Chart'
import { Button, Segmented } from '../kit/controls'
import { item, Rows } from '../kit/lists'
import { Dialog } from '../kit/overlay'
import { clock, cx, figure, meters } from '../lib/format'
import { t } from '../lib/t'
import { type Data, type Film, seek } from './types'

/** One column of the readings along the flight, with its gaps. */
export function series(data: Data, column: number): Point[] {
  const cuts = new Set(data.cuts)
  const out: Point[] = []
  data.rows.forEach((row, i) => {
    const at = row[0] as number
    if (cuts.has(i)) out.push([at, null])
    out.push([at, row[column] as number | null])
  })
  return out
}

type Second = 'height' | 'battery' | 'link' | 'speed'

// The `compact:` variant of app.css: there two charts are too narrow to read, so one is shown.
const COMPACT = '(max-width: 1119px), (max-height: 699px)'

export function useCompact() {
  const [compact, setCompact] = useState(() => matchMedia(COMPACT).matches)
  useEffect(() => {
    const query = matchMedia(COMPACT)
    const look = () => setCompact(query.matches)
    query.addEventListener('change', look)
    return () => query.removeEventListener('change', look)
  }, [])
  return compact
}

export function Charts({ data, film }: { data: Data; film: Film }) {
  const compact = useCompact()
  const [chosen, setChosen] = useState<Second>(compact ? 'height' : 'battery')
  // With room for two, the height is always the first.
  const second = !compact && chosen === 'height' ? 'battery' : chosen
  const [table, setTable] = useState(false)
  const points = useMemo(
    () => ({
      height: series(data, 1),
      speed: series(data, 2),
      battery: series(data, 3),
      link: series(data, 4),
    }),
    [data],
  )
  const shared = { from: 0, to: data.length, cursor: film.at, onCursor: seek, class: 'min-w-0 flex-1' }
  const charts = {
    height: (
      <Chart
        {...shared}
        label={t('Altura')}
        unit="m"
        digits={1}
        lines={[{ name: t('Altura'), points: points.height, ink: 'flare', area: true }]}
        floor={0}
      />
    ),
    battery: (
      <Chart
        {...shared}
        label={t('Batería')}
        unit="%"
        lines={[{ name: t('Batería'), points: points.battery }]}
        floor={0}
        ceiling={100}
      />
    ),
    link: (
      <Chart
        {...shared}
        label={t('Retraso del enlace')}
        unit="ms"
        lines={[{ name: t('Retraso del enlace'), points: points.link }]}
        floor={0}
      />
    ),
    speed: (
      <Chart
        {...shared}
        label={t('Velocidad')}
        unit="m/s"
        digits={1}
        lines={[{ name: t('Velocidad'), points: points.speed }]}
        floor={0}
      />
    ),
  }
  return (
    <div class="flex min-w-0 flex-1 flex-col gap-2 tight:h-72 tight:flex-none">
      <div class="flex min-h-0 flex-1 gap-6 compact:gap-4">
        {!compact && charts.height}
        {charts[second]}
      </div>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <Button kind="quiet" icon="table" aria-haspopup="dialog" onClick={() => setTable(true)}>
          <span class="compact:sr-only">{t('Ver los valores')}</span>
        </Button>
        <Segmented
          class="text-sm *:px-3 compact:*:px-2"
          label={t('Qué se dibuja')}
          value={second}
          onChange={setChosen}
          options={[
            ...(compact ? [{ value: 'height' as const, label: t('Altura') }] : []),
            { value: 'battery', label: t('Batería') },
            { value: 'link', label: t('Enlace') },
            { value: 'speed', label: t('Velocidad') },
          ]}
        />
      </div>
      {table && <Values data={data} at={film.at} onClose={() => setTable(false)} />}
    </div>
  )
}

const CELLS = 'grid grid-cols-[4.5rem_repeat(5,minmax(0,1fr))] gap-3 text-right tabular-nums'

/** The same readings as numbers. A row takes the flight to its instant. */
function Values({ data, at, onClose }: { data: Data; at: number; onClose: () => void }) {
  const ground = data.rows.some((row) => row[8] != null)
  const now = useMemo(
    () =>
      Math.max(
        0,
        data.rows.findLastIndex((row) => row[0] <= at),
      ),
    [data, at],
  )
  const cells = cx(CELLS, ground && 'grid-cols-[4.5rem_repeat(6,minmax(0,1fr))]!')
  return (
    <Dialog
      title={t('Valores del vuelo')}
      onClose={onClose}
      wide
      actions={<Button onClick={onClose}>{t('Cerrar')}</Button>}
    >
      <div aria-hidden="true" class={cx(cells, 'px-5 text-sm')}>
        <span class="text-left">{t('Tiempo')}</span>
        <span>{t('Altura')}</span>
        <span>{t('Velocidad')}</span>
        <span>{t('Batería')}</span>
        <span>{t('Retraso')}</span>
        <span>{t('Recorrido')}</span>
        {ground && <span>{t('Cota')}</span>}
      </div>
      <Rows items={data.rows} height={44} label={t('Valores del vuelo')} at={now} class="h-[50vh] text-paper">
        {(row, i) => (
          <button
            type="button"
            class={cx(item(i === now), cells, 'h-full')}
            aria-current={i === now}
            onClick={() => {
              seek(Math.min(row[0], data.length))
              onClose()
            }}
          >
            <span class="text-left">{clock(row[0])}</span>
            <span>{row[1] == null ? figure(null) : `${figure(row[1], 1)} m`}</span>
            <span>{row[2] == null ? figure(null) : `${figure(row[2], 1)} m/s`}</span>
            <span>{row[3] == null ? figure(null) : `${figure(row[3])} %`}</span>
            <span>{row[4] == null ? figure(null) : `${figure(row[4])} ms`}</span>
            <span>{meters(row[5])}</span>
            {ground && <span>{meters(row[8])}</span>}
          </button>
        )}
      </Rows>
      {data.every > 1 && <p class="text-sm">{t('Se enseña una lectura de cada ~', data.every)}</p>}
    </Dialog>
  )
}
