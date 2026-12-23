import { useEffect, useRef, useState } from 'preact/hooks'
import { ask, useSlice } from '../../bridge/client'
import { Button, Field, Slider, Switch, takeFocus } from '../../kit/controls'
import { Icon } from '../../kit/Icon'
import { Empty } from '../../kit/layout'
import { item, Rows } from '../../kit/lists'
import { Num } from '../../kit/Num'
import { Popover, Sure, useLayer } from '../../kit/overlay'
import { cx, figure } from '../../lib/format'
import { t } from '../../lib/t'
import { goTo } from '../mode'
import { about, count, far, place } from './read'
import { area, center, route, view } from './state'
import type { Plan } from './types'

const back = () => {
  view.value = 'points'
}
const metres = (value: number) => `${figure(value)} m`

/** What is open: a part of the panel or, by its place in the route, a point. */
type Open = typeof view.value | number

/** The title of a part of the panel, with the way back. */
function Back({ title, onBack, end }: { title: string; onBack: () => void; end?: preact.ComponentChildren }) {
  useLayer(onBack)
  return (
    <header class="flex min-h-14 shrink-0 items-center gap-1 border-line border-b">
      <Button kind="quiet" icon="arrow-left" label={t('Volver')} class="-ml-3" autofocus onClick={onBack} />
      <h2 class="mr-auto min-w-0 truncate font-semibold text-md">{title}</h2>
      {end}
    </header>
  )
}

function Totals({ plan }: { plan: Plan }) {
  const figures: [string, string, string][] = [
    [figure(plan.count), '', plan.count === 1 ? t('punto') : t('puntos')],
    [...far(plan.distance), t('de ruta')],
    [...about(plan.seconds), t('de vuelo')],
  ]
  return (
    <dl class="flex shrink-0 flex-wrap gap-x-7 gap-y-1 pb-4 compact:gap-x-5 compact:pb-3">
      {figures.map(([value, unit, label]) => (
        <div key={label} class="flex min-w-0 flex-col-reverse">
          <dt class="truncate text-paper-3 text-sm">{label}</dt>
          <dd class="flex items-baseline gap-1">
            <Num value={value} class="text-d2" />
            {unit && <span class="text-paper-2">{unit}</span>}
          </dd>
        </div>
      ))}
    </dl>
  )
}

/** Opens one of the other parts of the panel, and gets the focus back from it. */
function Opens({
  title,
  detail,
  to,
  from,
}: {
  title: string
  detail?: string
  to: typeof view.value
  from: Open
}) {
  return (
    <button
      type="button"
      ref={from === to ? takeFocus : undefined}
      onClick={() => {
        view.value = to
      }}
      class="flex min-h-11 w-full items-center gap-3 border-line border-t text-left hover:text-paper"
    >
      <span class="mr-auto truncate font-medium">{title}</span>
      {detail && <span class="shrink-0 text-paper-3 tabular-nums">{detail}</span>}
      <Icon name="chevron-right" size={18} class="text-paper-3" />
    </button>
  )
}

/** Saving, taking it elsewhere and, with the right aircraft, sending it. */
function Actions({ plan }: { plan: Plan }) {
  const [more, setMore] = useState(false)
  const empty = !plan.count
  const upload = plan.upload !== 'other'
  const save = plan.dirty || empty ? t('Guardar el plan') : t('Guardado')
  return (
    <footer class="grid shrink-0 gap-2 border-line border-t pt-4 compact:pt-3">
      {/* In a short window one row: every other one hides a point of the plan. At 200 % the words need two. */}
      <div class="relative flex flex-wrap gap-2">
        {upload && (
          <Button
            kind={plan.upload === 'ready' ? 'primary' : 'plain'}
            icon="upload"
            class="w-full min-w-0 compact:w-auto compact:flex-1 compact:px-2 tight:w-full tight:flex-none compact:[&>svg]:hidden tight:[&>svg]:block"
            busy={plan.upload === 'sending'}
            disabled={empty || plan.upload !== 'ready' || plan.terrain === 'computing'}
            onClick={() => ask('plan.review')}
          >
            {plan.upload === 'sending' ? t('Subiendo el plan') : t('Subir al dron')}
          </Button>
        )}
        <Button
          kind={plan.upload === 'ready' ? 'plain' : 'primary'}
          icon={plan.dirty ? 'download' : 'check'}
          class={cx(
            'min-w-0 flex-1',
            upload && 'compact:w-11 compact:flex-none compact:px-0 tight:w-auto tight:flex-1 tight:px-4.5',
          )}
          title={save}
          disabled={empty || !plan.dirty}
          onClick={() => ask('plan.save')}
        >
          <span class={cx(upload && 'compact:sr-only tight:not-sr-only')}>{save}</span>
        </Button>
        <Button
          icon="ellipsis-vertical"
          label={t('Copiar, exportar o vaciar')}
          pressed={more}
          onClick={() => setMore(!more)}
        />
        {more && (
          <Popover
            label={t('Copiar, exportar o vaciar')}
            onClose={() => setMore(false)}
            class="right-0 bottom-13 grid w-64 p-1.5"
          >
            {(
              [
                ['copy', 'plan.copy', {}, t('Guardar una copia')],
                ['file-down', 'plan.export', { format: 'gpx' }, t('Exportar GPX')],
                ['file-down', 'plan.export', { format: 'kml' }, t('Exportar KML')],
                ['trash-2', 'plan.clear', {}, t('Quitar todos los puntos')],
              ] as const
            ).map(([icon, name, args, label]) => (
              <Button
                key={label}
                kind="quiet"
                icon={icon}
                class="justify-start!"
                disabled={empty}
                onClick={() => {
                  setMore(false)
                  ask(name, args)
                }}
              >
                {label}
              </Button>
            ))}
            {!plan.fromHome && !empty && (
              <p class="px-3 py-2 text-paper-3 text-sm">
                {t('Sin el punto de casa del dron, GPX y KML salen sin altura')}
              </p>
            )}
          </Popover>
        )}
      </div>
      {plan.upload === 'other' && (
        <p class="text-paper-3 text-sm">{t('Solo se puede subir a drones con autopiloto MAVLink')}</p>
      )}
      {plan.upload === 'position' && (
        <p class="text-paper-2 text-sm">{t('Para subirlo, el dron tiene que enviar su posición')}</p>
      )}
      {plan.upload === 'blocked' && (
        <p class="text-paper-2 text-sm">{t('Para subirlo, el dron tiene que estar desarmado y en tierra')}</p>
      )}
    </footer>
  )
}

const ROW = 44

function Points({ plan, from }: { plan: Plan; from: Open }) {
  const points = route.value.points
  // The list follows a point just laid, and stays put otherwise.
  const before = useRef(points.length)
  const grew = before.current > 0 && points.length > before.current
  useEffect(() => {
    before.current = points.length
  })
  return (
    <>
      <header class="shrink-0 pt-3 compact:pt-2">
        <button
          type="button"
          ref={from === 'plans' ? takeFocus : undefined}
          onClick={() => {
            view.value = 'plans'
          }}
          class="-mx-2 flex min-h-11 max-w-full items-center gap-2 px-2 text-left hover:bg-plate-2"
        >
          <span class="display truncate text-d2">{plan.name}</span>
          <Icon name="chevron-down" size={20} class="text-paper-3" />
          <span class="sr-only">{t('Cambiar de plan')}</span>
        </button>
        <p class="h-6 text-paper-3 text-sm">{plan.dirty && plan.count > 0 && t('Cambios sin guardar')}</p>
      </header>
      {plan.count ? (
        <>
          <Totals plan={plan} />
          <Rows
            items={points}
            at={grew ? points.length - 1 : typeof from === 'number' ? from : undefined}
            height={ROW}
            label={t('Puntos del plan')}
            class="-mx-6 min-h-0 flex-1 border-line border-t pb-5 compact:-mx-4 tight:h-40 tight:flex-none"
          >
            {([, , alt, hold, photo], i) => (
              <button
                type="button"
                ref={from === i ? takeFocus : undefined}
                class={cx(item(false), 'px-6! compact:px-4!')}
                onClick={() => ask('plan.select', { index: i })}
              >
                <span class="w-12 shrink-0 text-paper-3 tabular-nums">{i + 1}</span>
                <span class="mr-auto font-medium tabular-nums">{metres(alt)}</span>
                {hold > 0 && (
                  <span class="flex items-center gap-1.5 text-paper-2 text-sm tabular-nums">
                    <Icon name="clock" size={16} />
                    {`${figure(hold)} s`}
                  </span>
                )}
                {photo && (
                  <span class="flex text-paper-2" title={t('Foto')}>
                    <Icon name="camera" size={18} />
                    <span class="sr-only">{t('Foto')}</span>
                  </span>
                )}
                <Icon name="chevron-right" size={18} class="text-paper-3" />
              </button>
            )}
          </Rows>
        </>
      ) : (
        <div class="min-h-0 flex-1 overflow-y-auto">
          <p class="display pt-2 text-d2">{t('Toca el mapa para poner el primer punto')}</p>
          <p class="pt-3 text-paper-2">
            {t('Arrastra los puntos para moverlos. El plan se vuela en el orden en que los pones.')}
          </p>
          <div class="grid justify-items-start gap-2 pt-5">
            {plan.plans.length > 0 && (
              <Button
                icon="folder-open"
                onClick={() => {
                  view.value = 'plans'
                }}
              >
                {t('Abrir un plan guardado')}
              </Button>
            )}
            <Button icon="file-down" onClick={() => ask('plan.import')}>
              {t('Importar GPX')}
            </Button>
          </div>
        </div>
      )}
      <div class="foot relative shrink-0">
        <Opens
          title={t('Ajustes del vuelo')}
          detail={`${metres(plan.alt)} · ${figure(plan.speed)} m/s`}
          to="flight"
          from={from}
        />
        <Opens title={t('Cubrir una zona')} to="grid" from={from} />
      </div>
      <Actions plan={plan} />
    </>
  )
}

function Point({ plan, point }: { plan: Plan; point: NonNullable<Plan['selected']> }) {
  const [wrong, setWrong] = useState(false)
  const { index, lat, lon, alt, hold, photo } = point
  // biome-ignore lint/correctness/useExhaustiveDependencies: the mistake was about the point before.
  useEffect(() => setWrong(false), [index])
  const change = (args: Record<string, unknown>) => ask('plan.point', { index, ...args })
  const go = (to: number) => ask('plan.select', { index: to })
  return (
    <>
      <Back
        title={t('Punto ~ de ~', figure(index + 1), figure(plan.count))}
        onBack={() => go(-1)}
        end={
          <>
            <Button
              kind="quiet"
              icon="chevron-left"
              label={t('Punto anterior')}
              disabled={index === 0}
              onClick={() => go(index - 1)}
            />
            <Button
              kind="quiet"
              icon="chevron-right"
              label={t('Punto siguiente')}
              class="-mr-3"
              disabled={index + 1 >= plan.count}
              onClick={() => go(index + 1)}
            />
          </>
        }
      />
      <div key={index} class="-mr-2 grid min-h-0 flex-1 content-start gap-4 overflow-y-auto pt-4 pr-2 pb-4">
        <div class="grid">
          <span class="text-paper-2 text-sm">{t('Altura sobre el despegue')}</span>
          <Slider
            label={t('Altura sobre el despegue')}
            value={alt}
            min={5}
            max={120}
            format={metres}
            onChange={(alt) => change({ alt })}
          />
        </div>
        <div class="grid">
          <span class="text-paper-2 text-sm">{t('Espera en el punto')}</span>
          <Slider
            label={t('Espera en el punto')}
            value={hold}
            min={0}
            max={600}
            step={5}
            format={(value) => `${figure(value)} s`}
            onChange={(hold) => change({ hold })}
          />
        </div>
        <div class="flex items-center gap-4">
          <div class="min-w-0 flex-1">
            <div class="font-medium">{t('Marcar para foto')}</div>
            <div class="text-paper-3 text-sm">{t('El dron no dispara solo: la marca es para ti')}</div>
          </div>
          <Switch label={t('Marcar para foto')} on={photo} onChange={(photo) => change({ photo })} />
        </div>
        <Field
          label={t('Latitud y longitud')}
          value={`${lat.toFixed(6)}, ${lon.toFixed(6)}`}
          error={wrong ? t('Escribe dos números, como 40.4168, -3.7038') : null}
          onCommit={(text) => {
            const to = place(text)
            setWrong(!to)
            if (!to) return
            ask('plan.move', { index, ...to })
            goTo({ center: [to.lon, to.lat] })
          }}
        />
        <div class="flex flex-wrap gap-2">
          <Button
            icon="locate-fixed"
            onClick={() => {
              const at = center.value
              if (at) ask('plan.move', { index, lon: at[0], lat: at[1] })
            }}
          >
            {t('Traer al centro')}
          </Button>
          <Button icon="trash-2" onClick={() => ask('plan.remove', { index })}>
            {t('Quitar el punto')}
          </Button>
        </div>
      </div>
    </>
  )
}

function Plans({ plan }: { plan: Plan }) {
  const [drop, setDrop] = useState<Plan['plans'][number] | null>(null)
  const open = (name: 'plan.new' | 'plan.open', args = {}) => {
    ask(name, args)
    back()
  }
  return (
    <>
      <Back title={t('Planes guardados')} onBack={back} />
      {plan.plans.length ? (
        <Rows
          items={plan.plans}
          height={60}
          label={t('Planes guardados')}
          class="-mx-6 min-h-0 flex-1 compact:-mx-4"
        >
          {(saved) => (
            <>
              <button
                type="button"
                aria-current={saved.id === plan.id}
                class={cx(item(saved.id === plan.id), 'min-w-0 pr-2! pl-6! compact:pl-4!')}
                onClick={() => open('plan.open', { id: saved.id })}
              >
                <span class="min-w-0">
                  <span class="block truncate font-medium">{saved.name}</span>
                  <span class="block text-paper-3 text-sm">{count(saved.count)}</span>
                </span>
              </button>
              <span class="flex items-center border-line border-b pr-3 compact:pr-1">
                <Button
                  kind="quiet"
                  icon="trash-2"
                  label={t('Borrar el plan «~»', saved.name)}
                  onClick={() => setDrop(saved)}
                />
              </span>
            </>
          )}
        </Rows>
      ) : (
        <div class="min-h-0 flex-1 overflow-y-auto">
          <Empty icon="route" title={t('No hay planes guardados')}>
            {t('Los planes que guardes aparecerán aquí.')}
          </Empty>
        </div>
      )}
      <footer class="grid shrink-0 gap-2 border-line border-t pt-4 compact:pt-3">
        <Button kind="primary" icon="plus" onClick={() => open('plan.new')}>
          {t('Plan nuevo')}
        </Button>
        <Button
          icon="file-down"
          onClick={() => {
            ask('plan.import')
            back()
          }}
        >
          {t('Importar GPX')}
        </Button>
      </footer>
      {drop && (
        <Sure
          title={t('¿Borrar el plan «~»?', drop.name)}
          yes={t('Borrar el plan')}
          onYes={() => ask('plan.delete', { id: drop.id })}
          onClose={() => setDrop(null)}
        >
          <p>{t('El archivo se borra de este equipo. No se puede deshacer.')}</p>
        </Sure>
      )}
    </>
  )
}

function Flight({ plan }: { plan: Plan }) {
  const set = (args: Record<string, unknown>) => ask('plan.set', args)
  const slider = (
    name: 'alt' | 'speed' | 'margin',
    label: string,
    help: string,
    value: number,
    min: number,
    max: number,
    format: (value: number) => string,
    step = 1,
  ) => (
    <div class="grid">
      <span class="font-medium">{label}</span>
      <Slider
        label={label}
        value={value}
        min={min}
        max={max}
        step={step}
        format={format}
        onChange={(value) => set({ [name]: value })}
      />
      <span class="text-paper-3 text-sm">{help}</span>
    </div>
  )
  return (
    <>
      <Back title={t('Ajustes del vuelo')} onBack={back} />
      <div class="-mr-2 grid min-h-0 flex-1 content-start gap-6 overflow-y-auto pt-4 pr-2 pb-4">
        <Field
          label={t('Nombre del plan')}
          value={plan.name}
          maxLength={80}
          onCommit={(name) => set({ name })}
        />
        {slider(
          'alt',
          t('Altura de los puntos'),
          t('La de los puntos que pongas a partir de ahora'),
          plan.alt,
          5,
          120,
          metres,
        )}
        {plan.count > 0 && (
          <Button class="-mt-3 justify-self-start" onClick={() => ask('plan.allAlt')}>
            {t('Poner todos a ~', metres(plan.alt))}
          </Button>
        )}
        {slider(
          'speed',
          t('Velocidad'),
          t('Entre punto y punto'),
          plan.speed,
          1,
          15,
          (value) => `${figure(value, value % 1 ? 1 : 0)} m/s`,
          0.5,
        )}
        {slider(
          'margin',
          t('Margen sobre el terreno'),
          t('Los tramos que pasen más cerca del suelo se marcan'),
          plan.margin,
          2,
          50,
          metres,
        )}
      </div>
    </>
  )
}

function Grid({ plan }: { plan: Plan }) {
  const set = (args: Record<string, unknown>) => ask('plan.set', args)
  return (
    <>
      <Back title={t('Cubrir una zona')} onBack={back} />
      <div class="-mr-2 grid min-h-0 flex-1 content-start gap-6 overflow-y-auto pt-4 pr-2 pb-4">
        <p class="text-paper-2">
          {t('Mueve el mapa hasta que el recuadro cubra la zona. Cometa la recorre en pasadas paralelas.')}
        </p>
        <div class="grid">
          <span class="font-medium">{t('Separación entre pasadas')}</span>
          <Slider
            label={t('Separación entre pasadas')}
            value={plan.spacing}
            min={15}
            max={200}
            step={5}
            format={metres}
            onChange={(spacing) => set({ spacing })}
          />
        </div>
        <div class="grid">
          <span class="font-medium">{t('Giro de las pasadas')}</span>
          <Slider
            label={t('Giro de las pasadas')}
            value={plan.heading}
            min={0}
            max={175}
            step={5}
            format={(value) => `${figure(value)}°`}
            onChange={(heading) => set({ heading })}
          />
          <span class="text-paper-3 text-sm">{t('A 0° van de oeste a este; a 90°, de sur a norte')}</span>
        </div>
      </div>
      <footer class="grid shrink-0 gap-2 border-line border-t pt-4 compact:pt-3">
        <Button
          kind="primary"
          icon="grid-3x3"
          disabled={!area.value}
          onClick={() => {
            ask('plan.grid', { area: area.value })
            back()
          }}
        >
          {t('Rellenar el recuadro')}
        </Button>
        <p class="text-paper-3 text-sm">{t('Los puntos quedan a ~ sobre el despegue', metres(plan.alt))}</p>
      </footer>
    </>
  )
}

export function Panel() {
  const plan = useSlice('plan')
  const part = view.value
  const open: Open = part === 'points' ? (plan?.selected?.index ?? part) : part
  // Of what was open before, for the list to give the focus back to what opened it.
  const before = useRef(open)
  const from = before.current
  useEffect(() => {
    before.current = open
  }, [open])
  if (!plan) return null
  return (
    <div class="-mb-6 flex h-[calc(100%+24px)] flex-col pb-4 compact:pb-3 tight:h-auto">
      {part === 'plans' ? (
        <Plans plan={plan} />
      ) : part === 'flight' ? (
        <Flight plan={plan} />
      ) : part === 'grid' ? (
        <Grid plan={plan} />
      ) : plan.selected ? (
        <Point plan={plan} point={plan.selected} />
      ) : (
        <Points plan={plan} from={from} />
      )}
    </div>
  )
}
