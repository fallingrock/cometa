import { ask, useSlice } from '../../bridge/client'
import { Chart } from '../../kit/Chart'
import { Button } from '../../kit/controls'
import { Icon } from '../../kit/Icon'
import { cx, figure } from '../../lib/format'
import { msg, t } from '../../lib/t'
import { mode } from '../mode'
import { far } from './read'
import { hover, profile } from './state'
import type { Plan, Profile } from './types'

/** Where the route runs closer to the ground than the margin, along its length. */
export function lowSpans({ dist, low }: Pick<Profile, 'dist' | 'low'>): [number, number][] {
  const out: [number, number][] = []
  dist.forEach((at, i) => {
    if (!low[i]) return
    const open = low[i - 1] ? out.at(-1) : undefined
    if (open) open[1] = at
    else out.push([at, at])
  })
  return out
}

/** The one thing to know about the ground under this plan. */
function verdict(plan: Plan): { text: string; warn?: boolean; relief?: boolean } {
  const margin = `${figure(plan.margin)} m`
  if (plan.low) {
    const count =
      plan.low === 1
        ? t('1 tramo a menos de ~ del suelo', margin)
        : t('~ tramos a menos de ~ del suelo', figure(plan.low), margin)
    const worst = plan.worst
    if (!worst) return { text: count, warn: true }
    // Rounded down: 14.7 m are not the 15 of the margin.
    const by = `${figure(Math.abs(Math.floor(worst.clearance)))} m`
    const lowest =
      worst.clearance < 0
        ? t('El peor llega al punto ~, ~ bajo el terreno', figure(worst.point + 1), by)
        : t('El peor llega al punto ~, a ~ del suelo', figure(worst.point + 1), by)
    return { text: `${count}. ${lowest}`, warn: true }
  }
  switch (plan.terrain) {
    case 'empty':
      return { text: t('El perfil del terreno aparece al poner puntos') }
    case 'computing':
      return { text: t('Calculando el terreno…') }
    case 'example':
      return { text: t('Terreno de ejemplo del simulador: no sirve para comprobar alturas'), warn: true }
    case 'none':
      return {
        text: t('No hay relieve descargado aquí: no se sabe a qué altura sobre el suelo pasa'),
        warn: true,
        relief: true,
      }
    case 'error':
      return { text: t('No se pudo calcular el perfil'), warn: true }
    case 'partial':
      return { text: t('Falta relieve en parte de la ruta: ahí no se comprueba'), warn: true, relief: true }
    default:
      return {
        text: [t('Según el relieve descargado, ningún tramo baja de ~', margin), !plan.fromHome && t(NO_HOME)]
          .filter(Boolean)
          .join('. '),
      }
  }
}

/** Heights are over the takeoff point: without it they start from the first of the route. */
export const NO_HOME = msg('Sin punto de casa: se supone que despegas desde el punto 1')

export default function Below() {
  const plan = useSlice('plan')
  const shown = plan?.count && plan.terrain !== 'none' && plan.terrain !== 'error' ? profile.value : null
  const said = plan && verdict(plan)
  const to = shown?.dist.at(-1) ?? 0
  const line = (values: (number | null)[]) =>
    (shown?.dist ?? []).map((x, i): [number, number | null] => [x, values[i] ?? null])
  return (
    <section
      aria-label={t('Perfil del terreno')}
      class="flex h-56 shrink-0 flex-col border-line border-t px-6 pt-1 pb-2 compact:h-44 compact:px-4 tight:h-auto"
    >
      <div class="flex min-h-12 flex-wrap items-center gap-x-3">
        {said?.warn && <Icon name="triangle-alert" class="text-amber" />}
        <p
          role="status"
          class={cx('mr-auto min-w-40 flex-1 text-sm', said?.warn ? 'text-paper' : 'text-paper-2')}
        >
          {said?.text}
        </p>
        {!!plan?.low && (
          <Button icon="arrow-right" onClick={() => ask('plan.nextLow')}>
            {t('Ver el siguiente')}
          </Button>
        )}
        {said?.relief && (
          <Button
            icon="download"
            onClick={() => {
              mode.value = 'download'
            }}
          >
            {t('Descargar relieve')}
          </Button>
        )}
      </div>
      {shown && to > 0 && (
        <Chart
          label={t('Altura sobre el mar')}
          unit="m"
          lines={[
            { name: t('Terreno'), points: line(shown.ground), ink: 'muted', area: true },
            ...(shown.route.some((v) => v !== null)
              ? [{ name: t('Ruta'), points: line(shown.route), ink: 'flare' as const }]
              : []),
          ]}
          spans={lowSpans(shown)}
          from={0}
          to={to}
          along={(x) => far(x).join(' ')}
          onCursor={(x) => {
            const i = shown.dist.findIndex((at) => at >= x)
            hover.value = shown.at[i] ?? null
          }}
          class="min-h-0 flex-1 tight:hidden"
        />
      )}
    </section>
  )
}
