import { useState } from 'preact/hooks'
import relief from '../assets/relief.svg'
import { ask, useSlice } from '../bridge/client'
import { Steps } from '../connect/Steps'
import type { Connect } from '../connect/types'
import { Button, Choices } from '../kit/controls'
import { Icon, type IconName } from '../kit/Icon'
import { Fact, Note, TEXT } from '../kit/layout'
import { Progress } from '../kit/lists'
import { Num } from '../kit/Num'
import { bytes, cx, figure, NONE } from '../lib/format'
import { msg, t } from '../lib/t'
import { Board } from './Board'
import { Sticks } from './Sticks'
import type { Bench, Check } from './types'

type Tab = 'summary' | 'axes' | 'rc' | 'failsafe' | 'blackbox'

const SUMMARY = { id: 'summary', name: msg('Resumen'), icon: 'list' } as const
const TABS: readonly { id: Tab; name: string; icon: IconName }[] = [
  SUMMARY,
  { id: 'axes', name: msg('Ejes'), icon: 'move' },
  { id: 'rc', name: msg('Receptor'), icon: 'radio' },
  { id: 'failsafe', name: msg('Failsafe'), icon: 'shield' },
  { id: 'blackbox', name: msg('Caja negra'), icon: 'box' },
]

/** How each part is going, in two words, under its name. */
function status(tab: Tab, bench: Bench): string {
  if (bench.waiting) return NONE
  switch (tab) {
    case 'summary':
      return bench.verdict
    case 'axes':
      if (bench.axes.state === 'done') return t('~ de 6 bien', bench.axes.passed)
      return bench.axes.state === 'running' ? t('En curso') : t('Sin probar')
    case 'rc':
      if (!bench.rc.channels.length) return NONE
      return bench.rc.lost ? t('Sin emisora') : t('En vivo')
    case 'failsafe':
      if (bench.failsafe.passed) return t('Superado')
      if (bench.failsafe.failed) return t('Fallado')
      return bench.failsafe.running ? t('En curso') : t('Sin probar')
    case 'blackbox':
      if (bench.blackbox.supported === false) return t('No tiene')
      return bytes(bench.blackbox.used)
  }
}

/** Pretend screens can open on any part: `&tab=rc`. */
const opening = (): Tab =>
  (import.meta.env.DEV && (new URLSearchParams(location.search).get('tab') as Tab | null)) || 'summary'

/** The page of the flight controller on the cable: its drawing, held like the real one, and what it says. */
export default function BenchPage({ connect }: { connect: Connect }) {
  const bench = useSlice('bench')
  const [tab, setTab] = useState<Tab>(opening)
  if (!bench) return <main class="flex-1" />
  const Panel = PANELS[tab]
  return (
    <main class="flex min-w-0 flex-1 flex-col">
      <div class="flex min-h-0 flex-1">
        <Stage bench={bench} tab={tab} />
        <section
          aria-label={t('Banco USB')}
          class="flex w-116 shrink-0 flex-col border-line border-l bg-night compact:w-100 tight:w-80"
        >
          <header class="flex items-start gap-4 px-8 pt-8 pb-4 compact:px-6 compact:pt-4 compact:pb-3 tight:px-5">
            <div class="min-w-0 flex-1">
              <h1
                class="display line-clamp-2 break-all text-d3 compact:text-d2 tight:text-d1"
                title={bench.board ?? undefined}
              >
                {bench.board ?? 'Betaflight'}
              </h1>
              <p class="pt-1 text-paper-2">
                {[bench.firmware, t('Solo lectura')].filter(Boolean).join(' · ')}
              </p>
            </div>
            {connect.stop && <Button onClick={() => ask('connect.stop')}>{connect.stop.label}</Button>}
          </header>
          <p class="px-8 pb-5 text-amber text-sm compact:px-6 tight:px-5">
            {t('Cometa solo lee: no bloquea el armado. Quita las hélices antes de conectar la batería.')}
          </p>
          {/* A new tab starts at its top. The channels have nothing to focus: the page itself takes the keys. */}
          <div
            key={tab}
            {...(tab === 'rc' && { tabIndex: 0, role: 'region', 'aria-label': t('Receptor') })}
            class="min-h-0 flex-1 overflow-y-auto px-8 pb-8 compact:px-6 compact:pb-5 tight:px-5"
          >
            {bench.waiting ? (
              <div class="text-pretty">
                <Note tone="warn" title={bench.waiting}>
                  {t('Vuelve a enchufar el cable. Cometa sigue sola en cuanto la placa conteste.')}
                </Note>
              </div>
            ) : (
              <Panel {...bench} />
            )}
          </div>
        </section>
      </div>
      <Choices
        label={t('Partes del banco')}
        value={tab}
        options={TABS.map((one) => one.id)}
        onChange={setTab}
        class="grid h-24 shrink-0 grid-cols-5 border-line border-t bg-plate compact:h-18"
        each={(_, here) =>
          cx(
            'flex min-w-0 items-center gap-3 border-line border-r px-4 transition-colors last:border-0 compact:px-3 tight:px-2',
            here
              ? 'bg-plate-3 before:absolute before:inset-x-0 before:top-[-1px] before:h-0.75 before:bg-flare'
              : 'text-paper-2 hover:bg-plate-2 hover:text-paper',
          )
        }
      >
        {(id) => {
          const one = TABS.find((tab) => tab.id === id) ?? SUMMARY
          return (
            <>
              <Icon name={one.icon} size={28} class="compact:hidden" />
              <span class="min-w-0">
                <span class="block truncate font-semibold tight:text-sm">{t(one.name)}</span>
                <span class="block truncate text-paper-2 text-sm tight:whitespace-normal tight:text-balance tight:text-xs">
                  {status(one.id, bench)}
                </span>
              </span>
            </>
          )
        }}
      </Choices>
    </main>
  )
}

function Stage({ bench, tab }: { bench: Bench; tab: Tab }) {
  const { attitude: at, rc, axes } = bench
  const sticks = tab === 'rc' && rc.channels.length >= 4 && !bench.waiting
  const stick = (i: number) => ((rc.channels[i]?.us ?? 1500) - 1500) / 500
  // MSP_RC comes as roll, pitch, yaw, throttle. Where each sits depends on the radio's mode.
  const [roll, pitch, yaw, gas] = [stick(0), stick(1), stick(2), stick(3)]
  const first = rc.mode === 1
  return (
    <div class="relative flex min-w-0 flex-1 flex-col overflow-hidden">
      <img src={relief} alt="" class="absolute inset-0 h-full w-full object-cover" />
      <div class="relative flex min-h-0 flex-1 items-center justify-center p-6 compact:p-3">
        {sticks ? (
          <div class={cx('w-full', rc.lost && 'opacity-40')}>
            <Sticks
              left={[yaw, first ? pitch : gas]}
              right={[roll, first ? gas : pitch]}
              names={
                first
                  ? [t('Cabeceo y guiñada'), t('Gas y alabeo')]
                  : [t('Gas y guiñada'), t('Cabeceo y alabeo')]
              }
            />
          </div>
        ) : (
          <Board
            at={at}
            move={tab === 'axes' ? axes.move : null}
            passed={axes.passed}
            dim={!!bench.waiting}
          />
        )}
      </div>
      <dl class="relative grid grid-cols-3 gap-3 px-8 pb-6 compact:px-5 compact:pb-4 tight:gap-1 tight:px-3">
        <Angle label={t('Cabeceo')} value={at?.pitch} />
        <Angle label={t('Alabeo')} value={at?.roll} />
        <Angle label={t('Rumbo')} value={at?.yaw} digits={0} />
      </dl>
    </div>
  )
}

function Angle({ label, value, digits = 1 }: { label: string; value?: number; digits?: number }) {
  return (
    <div class="flex min-w-0 flex-col-reverse items-center">
      <dt class="max-w-full truncate text-paper-2 text-sm tight:text-xs">{label}</dt>
      <dd>
        <Num value={value == null ? NONE : `${figure(value, digits)}°`} class="text-d3 compact:text-d2" />
      </dd>
    </div>
  )
}

const MARKS = {
  warn: { icon: 'triangle-alert', label: msg('Atención') },
  danger: { icon: 'octagon-alert', label: msg('Problema') },
} as const

function Look({ check }: { check: Check }) {
  const mark = MARKS[check.tone === 'danger' ? 'danger' : 'warn']
  return (
    <li class="flex gap-3 border-line border-b py-3.5">
      <span class={cx('pt-0.5', TEXT[check.tone])}>
        <Icon name={mark.icon} />
        <span class="sr-only">{t(mark.label)}</span>
      </span>
      <div class="grid min-w-0 gap-1">
        <h2 class="font-semibold">{check.title}</h2>
        <p class="text-paper-2">{check.why}</p>
        {check.action && <p>{check.action}</p>}
        <Flags check={check} />
        {check.value && <p class="break-words text-paper-3 text-sm tabular-nums">{check.value}</p>}
      </div>
    </li>
  )
}

function Flags({ check }: { check: Check }) {
  if (!check.flags.length) return null
  return (
    <ul class="grid gap-1.5 py-1">
      {check.flags.map((flag) => (
        <li key={flag.name} class="text-sm">
          <span class={cx('font-mono', TEXT[flag.tone])}>{flag.name}</span>
          <span class="text-paper-2"> {flag.why}</span>
        </li>
      ))}
    </ul>
  )
}

/** A part that is fine or not looked at: counted, and opened only if wanted. */
function Folded({ title, checks, why }: { title: string; checks: Check[]; why?: boolean }) {
  if (!checks.length) return null
  return (
    <details class="group border-line border-b">
      <summary class="flex h-12 list-none items-center gap-2 font-medium text-paper-2 hover:text-paper">
        <Icon name="chevron-right" size={18} class="transition-transform group-open:rotate-90" />
        {title}
      </summary>
      <ul class="grid gap-2.5 pb-4 pl-6">
        {checks.map((check) => (
          <li key={check.id} class="min-w-0">
            <span class="block font-medium">{check.title}</span>
            <span class="block break-words text-paper-2 text-sm">
              {why ? check.why : check.value || check.why}
            </span>
            <Flags check={check} />
          </li>
        ))}
      </ul>
    </details>
  )
}

function Summary(bench: Bench) {
  const { review, good, skipped, power, update, report, tone } = bench
  const old = power.age != null && t('Dato de hace ~ s', figure(power.age))
  return (
    <>
      <p class={cx('display flex items-center gap-3 pb-3 text-d2', tone !== 'idle' && TEXT[tone])}>
        {bench.verdict}
      </p>
      <Button
        kind="primary"
        icon="save"
        class="w-full"
        disabled={!report.can}
        onClick={() => ask('bench.report')}
      >
        {report.label}
      </Button>
      {review.length > 0 && (
        <ul class="pt-2">
          {review.map((check) => (
            <Look key={check.id} check={check} />
          ))}
        </ul>
      )}
      <div class={cx(!review.length && 'pt-3')}>
        <Folded title={t('Comprobaciones bien: ~', good.length)} checks={good} />
        <Folded title={t('Sin comprobar: ~', skipped.length)} checks={skipped} why />
      </div>

      <h2 class="pt-6 font-semibold text-md">{t('Lecturas')}</h2>
      <dl>
        <Fact label={t('Batería')}>
          {power.volts == null
            ? NONE
            : power.cells === 0
              ? t('Sin batería, solo USB')
              : `${figure(power.volts, 2)} V · ${power.cells}S`}
        </Fact>
        <Fact label={t('Consumo')}>{power.cells ? `${figure(power.amps, 2)} A` : NONE}</Fact>
        <Fact label={t('Carga del procesador')}>{power.load == null ? NONE : `${figure(power.load)} %`}</Fact>
        <Fact label={t('Temperatura')}>{power.celsius == null ? NONE : `${figure(power.celsius)} °C`}</Fact>
      </dl>
      {old && <p class="pt-2 text-amber text-sm">{old}</p>}

      <h2 class="pt-6 pb-1 font-semibold text-md">{t('Firmware')}</h2>
      <p class={cx('pb-3 text-sm', update.tone === 'idle' ? 'text-paper-2' : TEXT[update.tone])}>
        {update.note}
      </p>
      <Button icon="globe" busy={update.busy} onClick={() => ask('bench.update')}>
        {t('Buscar versiones nuevas')}
      </Button>
      <p class="pt-2 text-paper-3 text-sm">
        {t('Cometa no actualiza la placa: eso se hace en el Configurator.')}
      </p>
      <p class="pt-6 text-paper-3 text-sm tabular-nums">{bench.reads}</p>
    </>
  )
}

function Lead({ title, children }: { title: string; children: preact.ComponentChildren }) {
  return (
    <div class="pb-4">
      <h2 class="display pb-2 text-d2">{title}</h2>
      <p class="text-paper-2">{children}</p>
    </div>
  )
}

function Axes({ axes }: Bench) {
  const running = axes.state === 'running'
  const title = running
    ? (axes.prompt ?? '').replace(/[.。]$/, '')
    : axes.state === 'done'
      ? t('~ de 6 movimientos bien', axes.passed)
      : t('¿Responde hacia donde toca?')
  return (
    <>
      <Lead title={title}>
        {running
          ? t('Haz el movimiento del dibujo y vuelve a dejarla plana.')
          : t('Coge la placa sin batería y haz seis movimientos. Cometa mira si gira igual.')}
      </Lead>
      {running ? (
        <div class="grid gap-3 pb-6">
          <Progress label={t('Movimiento')} value={axes.progress} />
          <div class="flex flex-wrap gap-2">
            <Button onClick={() => ask('bench.axes', { do: 'skip' })}>{t('No responde, saltar')}</Button>
            <Button kind="quiet" onClick={() => ask('bench.axes', { do: 'reset' })}>
              {t('Dejar la prueba')}
            </Button>
          </div>
        </div>
      ) : (
        <Button
          kind="primary"
          icon="play"
          class="mb-6 w-full"
          disabled={!axes.start.can}
          onClick={() => ask('bench.axes', { do: 'start' })}
        >
          {axes.start.label}
        </Button>
      )}
      <Steps steps={axes.steps} />
    </>
  )
}

function Receiver({ rc }: Bench) {
  if (!rc.channels.length)
    return <Lead title={t('Sin canales')}>{t('La placa todavía no ha dado los canales del receptor.')}</Lead>
  return (
    <>
      {rc.lost ? (
        <Lead title={t('No llega la emisora')}>
          {t('Es normal si está apagada o sin enlazar. Enciéndela para ver los canales moverse.')}
        </Lead>
      ) : (
        <Lead title={t('Mueve la emisora')}>
          {t('Cada barra tiene que seguir a su palanca o a su interruptor.')}
        </Lead>
      )}
      <ul class={cx('grid', rc.lost && 'text-paper-3')}>
        {rc.channels.map((channel) => (
          <li
            key={channel.name}
            class="grid grid-cols-[96px_1fr_48px] items-center gap-3 border-line border-b py-1.5"
          >
            <span class="min-w-0">
              <span class="block truncate font-medium">{channel.name}</span>
              {channel.does && (
                <span class="block break-words text-paper-2 text-xs">{channel.does.toLowerCase()}</span>
              )}
            </span>
            <span class="relative h-3 bg-plate-2" aria-hidden="true">
              <span
                class={cx('absolute inset-y-0 left-0', rc.lost ? 'bg-line-2' : 'bg-paper')}
                style={{ width: `${Math.min(100, Math.max(0, (channel.us - 900) / 12))}%` }}
              />
              <span class="absolute -inset-y-1 left-1/2 w-px bg-paper-3" />
            </span>
            <span class="text-right text-sm tabular-nums">{channel.us}</span>
          </li>
        ))}
      </ul>
    </>
  )
}

function Failsafe({ failsafe }: Bench) {
  return (
    <>
      <div class="pb-4">
        <h2 class={cx('display pb-2 text-d2', failsafe.tone !== 'idle' && TEXT[failsafe.tone])}>
          {failsafe.title}
        </h2>
        <p class="text-paper-2" role="status">
          {failsafe.detail}
        </p>
      </div>
      {failsafe.running ? (
        <Button class="mb-6" onClick={() => ask('bench.failsafe', { do: 'reset' })}>
          {t('Dejar la prueba')}
        </Button>
      ) : (
        <Button
          kind="primary"
          icon="play"
          class="mb-6 w-full"
          disabled={!failsafe.start.can}
          onClick={() => ask('bench.failsafe', { do: 'start' })}
        >
          {failsafe.start.label}
        </Button>
      )}
      <Steps steps={failsafe.steps} />
    </>
  )
}

function Blackbox({ blackbox }: Bench) {
  if (blackbox.supported == null) return <Lead title={t('Leyendo la placa')}>{t('Un momento.')}</Lead>
  if (!blackbox.supported)
    return <Lead title={t('Sin caja negra')}>{t('Esta placa no tiene memoria para grabar los vuelos.')}</Lead>
  const { used, total, start } = blackbox
  const full = used != null && total ? used / total : 0
  return (
    <>
      <p class="display text-d3 tabular-nums">{bytes(used)}</p>
      <p class="pb-3 text-paper-2">{t('grabados de ~', bytes(total))}</p>
      <div class="mb-5 h-2 bg-plate-2" aria-hidden="true">
        <div
          class={cx('h-full', full >= 0.8 ? 'bg-amber' : 'bg-paper')}
          style={{ width: `${full * 100}%` }}
        />
      </div>
      {blackbox.state === 'downloading' ? (
        <div class="grid gap-3">
          <Progress
            label={t('Descargando')}
            detail={`${bytes(blackbox.done)} / ${bytes(blackbox.size)}`}
            value={blackbox.size ? blackbox.done / blackbox.size : null}
          />
          <p class="text-paper-2 text-sm">{t('La placa no se lee mientras tanto. No la desenchufes.')}</p>
          <Button class="justify-self-start" onClick={() => ask('bench.blackbox', { do: 'cancel' })}>
            {t('Cancelar la descarga')}
          </Button>
        </div>
      ) : (
        <>
          <Button
            kind="primary"
            icon="download"
            class="w-full"
            disabled={!start.can}
            onClick={() => ask('bench.blackbox', { do: 'download' })}
          >
            {start.label}
          </Button>
          <p class="pt-2 text-paper-2 text-sm">
            {start.why ?? t('Se copia a tu ordenador. La placa no se borra.')}
          </p>
        </>
      )}
      <div class="grid gap-3 pt-5">
        {blackbox.state === 'failed' && <Note tone="danger" title={blackbox.message} />}
        {blackbox.state === 'cancelled' && <Note tone="warn" title={t('Descarga cancelada')} />}
        {blackbox.state === 'done' && (
          <Note tone="ok" title={t('Guardada y comprobada')}>
            <span class="break-all">
              {blackbox.file} · SHA-256 {blackbox.sha}…
            </span>
          </Note>
        )}
      </div>
      {blackbox.logs.length > 0 && (
        <ul class="pt-4">
          {blackbox.logs.map((log) => (
            <li key={log.index} class="flex items-baseline gap-4 border-line border-b py-2.5">
              <span class="min-w-0 flex-1">
                <span class="block font-medium">{t('Vuelo ~', log.index)}</span>
                <span class="block text-paper-2 text-sm">
                  {log.date?.slice(0, 16).replace('T', ' ') ?? t('Sin fecha')}
                </span>
              </span>
              <span class="text-paper-2 text-sm tabular-nums">
                {log.volts == null ? NONE : `${figure(log.volts, 2)} V`}
              </span>
              <span class="tabular-nums">{bytes(log.bytes)}</span>
            </li>
          ))}
        </ul>
      )}
    </>
  )
}

const PANELS: Record<Tab, (bench: Bench) => preact.ComponentChild> = {
  summary: Summary,
  axes: Axes,
  rc: Receiver,
  failsafe: Failsafe,
  blackbox: Blackbox,
}
