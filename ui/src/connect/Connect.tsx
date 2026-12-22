import { useState } from 'preact/hooks'
import relief from '../assets/relief.svg'
import { ask, useSlice } from '../bridge/client'
import { Button, Choices, Field, Segmented, Select, Switch } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Note, TEXT } from '../kit/layout'
import { cx } from '../lib/format'
import { t } from '../lib/t'
import DRONES from './drones.json'
import type { Connect, Family, Step } from './types'

interface Kind {
  id: Family
  name: string
  how: string
  drawing: keyof typeof DRONES
}
const NEO: Kind = { id: 'neo', name: 'DJI Neo', how: 'Bluetooth y Wi-Fi', drawing: 'neo' }
const FAMILIES: Kind[] = [
  NEO,
  { id: 'fpv', name: 'BETAFPV', how: 'ELRS y HDMI', drawing: 'whoop' },
  { id: 'mav', name: 'MAVLink', how: 'ArduPilot y PX4', drawing: 'quad' },
  { id: 'usb', name: 'Betaflight', how: 'Banco USB', drawing: 'board' },
  { id: 'sim', name: 'Simulador', how: 'Vuela sin dron', drawing: 'neo' },
]

function Drawing({ of, class: cls }: { of: keyof typeof DRONES; class?: string }) {
  const { vb, g } = DRONES[of]
  return (
    <svg
      class={cls}
      viewBox={vb}
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      aria-hidden="true"
      // biome-ignore lint/security/noDangerouslySetInnerHtml: our own drawings
      dangerouslySetInnerHTML={{ __html: g }}
    />
  )
}

/** The way to the aircraft, on the thread: what is done is Flare, what is left is a thin line. */
function Steps({ steps }: { steps: Step[] }) {
  return (
    <ol class="grid">
      {steps.map((step, i) => {
        const last = i === steps.length - 1
        const passed = step.state === 'done'
        return (
          <li
            key={step.label}
            class="relative flex gap-4 pb-5 last:pb-0"
            aria-current={step.state === 'now' ? 'step' : undefined}
          >
            {!last && (
              <span
                class={cx(
                  'absolute top-3 bottom-0 left-[5px] w-0.5 translate-y-1',
                  passed ? 'bg-flare' : 'bg-line-2',
                )}
              />
            )}
            <span
              class={cx(
                'relative mt-1.5 size-3 shrink-0 rotate-45 border-2',
                passed && 'border-flare bg-flare',
                step.state === 'now' && 'border-flare bg-night',
                step.state === 'todo' && 'border-line-2 bg-night',
                step.state === 'failed' && 'border-red bg-red',
              )}
            />
            <span class="min-w-0">
              <span class={cx('block font-medium', step.state === 'todo' && 'text-paper-2')}>
                {step.label}
              </span>
              {step.detail && (
                <span class={cx('block text-sm', step.state === 'failed' ? 'text-red' : 'text-paper-2')}>
                  {step.detail}
                </span>
              )}
            </span>
          </li>
        )
      })}
    </ol>
  )
}

function Neo({ neo }: Connect) {
  const [ssid, setSsid] = useState(neo.ssid)
  const [key, setKey] = useState('')
  const [shown, setShown] = useState(false)
  return (
    <More title={t('Conectar a mano')}>
      <p class="text-paper-2 text-sm">
        {t('Si el Bluetooth falla, escribe la red y la clave que muestra la app de DJI.')}
      </p>
      <Field label={t('Red Wi-Fi del dron')} value={ssid} onInput={setSsid} />
      <Field
        label={t('Clave')}
        secret={!shown}
        value={key}
        placeholder={neo.hasKey ? t('Guardada') : undefined}
        onInput={setKey}
        end={
          <Button
            kind="quiet"
            icon={shown ? 'eye-off' : 'eye'}
            label={shown ? t('Ocultar la clave') : t('Ver la clave')}
            onClick={() => setShown(!shown)}
          />
        }
      />
      <div class="flex flex-wrap gap-2">
        <Button onClick={() => ask('connect.wifi', { ssid, key })}>{t('Conectar por Wi-Fi')}</Button>
        <Button kind="quiet" onClick={() => ask('connect.udp')}>
          {t('Ya estoy en su red')}
        </Button>
        {neo.paired && (
          <Button kind="quiet" onClick={() => ask('connect.repair')}>
            {t('Emparejar de nuevo')}
          </Button>
        )}
      </div>
    </More>
  )
}

function Fpv({ fpv }: Connect) {
  return (
    <>
      <div class="grid gap-3">
        <Pick label={t('Radio')}>
          <Select
            label={t('Radio')}
            value={fpv.port}
            options={fpv.ports}
            onChange={(port) => ask('connect.fpv', { port })}
          />
        </Pick>
        <Pick label={t('Vídeo')} detail={fpv.video.note} tone={fpv.video.tone}>
          <Select
            label={t('Vídeo')}
            value={fpv.video.device}
            options={fpv.video.devices}
            onChange={(device) => ask('connect.fpv', { device })}
          />
        </Pick>
        <div class="flex gap-2">
          <Button
            icon={fpv.video.open ? 'video' : 'play'}
            pressed={fpv.video.open}
            onClick={() => ask('capture')}
          >
            {fpv.video.open ? t('Cerrar el vídeo') : t('Abrir el vídeo')}
          </Button>
        </div>
      </div>
      <More title={t('Radio y armado')}>
        <Pick label={t('Canal de armado')}>
          <Segmented
            label={t('Canal de armado')}
            value={fpv.channel}
            options={fpv.channels}
            onChange={(channel) => ask('connect.fpv', { channel })}
          />
        </Pick>
        <Pick label={t('Velocidad del puerto')}>
          <Segmented
            label={t('Velocidad del puerto')}
            value={fpv.baud}
            options={fpv.bauds}
            onChange={(baud) => ask('connect.fpv', { baud })}
          />
        </Pick>
        <Pick
          label={t('Respuesta suave en modo Angle')}
          detail={t('Menos giro cerca del centro del mando.')}
          row
        >
          <Switch
            label={t('Respuesta suave en modo Angle')}
            on={fpv.angle}
            onChange={(angle) => ask('connect.fpv', { angle })}
          />
        </Pick>
      </More>
    </>
  )
}

function Mav({ mav }: Connect) {
  return (
    <div class="grid gap-3">
      <Field
        label={t('Dirección')}
        value={mav.endpoint}
        hint={t('udpin escucha; udpout llama al dron.')}
        onCommit={(endpoint) => ask('connect.mav', { endpoint })}
      />
      <div class="flex flex-wrap gap-2">
        {mav.presets.map((preset) => (
          <Button
            key={preset.endpoint}
            pressed={preset.endpoint === mav.endpoint}
            onClick={() => ask('connect.mav', { endpoint: preset.endpoint })}
          >
            {preset.label}
          </Button>
        ))}
      </div>
    </div>
  )
}

function Sim({ sim }: Connect) {
  return (
    <div class="grid gap-4">
      <Segmented
        label={t('Dron simulado')}
        value={sim.craft}
        options={sim.crafts}
        onChange={(craft) => ask('sim.set', { craft })}
      />
      <Choices
        label={t('Escena')}
        value={sim.scene}
        options={sim.scenes.map((scene) => scene.id)}
        onChange={(scene) => ask('sim.set', { scene })}
        class="grid grid-cols-3 gap-2"
        each={(_, here) =>
          cx('cut cut-8 edge grid', here ? 'bg-plate-3 [--edge:var(--color-paper)]' : 'bg-plate-2')
        }
      >
        {(id) => {
          const scene = sim.scenes.find((one) => one.id === id)
          return (
            <>
              <img src={scene?.picture} alt="" class="aspect-[4/3] w-full object-cover" />
              <span class="truncate px-3 py-2 font-medium text-sm">{scene?.name}</span>
            </>
          )
        }}
      </Choices>
    </div>
  )
}

function Pick({
  label,
  detail,
  tone,
  row,
  children,
}: {
  label: string
  detail?: string
  tone?: Connect['tone']
  row?: boolean
  children: preact.ComponentChildren
}) {
  const text = (
    <span class="min-w-0">
      <span class={cx('block', row ? 'font-medium' : 'text-paper-2 text-sm')}>{label}</span>
      {detail && row && <span class="block text-paper-2 text-sm">{detail}</span>}
    </span>
  )
  return (
    <div class={row ? 'flex items-center justify-between gap-4' : 'grid gap-1.5'}>
      {text}
      {children}
      {detail && !row && <span class={cx('text-sm', tone ? TEXT[tone] : 'text-paper-3')}>{detail}</span>}
    </div>
  )
}

function More({ title, children }: { title: string; children: preact.ComponentChildren }) {
  return (
    <details class="group border-line border-t">
      <summary class="flex h-12 list-none items-center gap-2 font-medium text-paper-2 hover:text-paper">
        <Icon name="chevron-right" size={18} class="transition-transform group-open:rotate-90" />
        {title}
      </summary>
      <div class="grid gap-3 pb-4">{children}</div>
    </details>
  )
}

const OPTIONS: Partial<Record<Family, (connect: Connect) => preact.ComponentChild>> = {
  neo: Neo,
  fpv: Fpv,
  mav: Mav,
  sim: Sim,
}

export default function ConnectPage() {
  const connect = useSlice('connect')
  if (!connect) return <main class="flex-1" />
  const chosen = FAMILIES.find((family) => family.id === connect.family) ?? NEO
  const Options = OPTIONS[connect.family]
  const live = connect.stage === 'live'
  const busy = connect.stage === 'connecting' || connect.stage === 'closing'
  return (
    <main class="flex min-w-0 flex-1 flex-col">
      <div class="flex min-h-0 flex-1">
        <div class="relative min-w-0 flex-1 overflow-hidden">
          <img src={relief} alt="" class="absolute inset-0 h-full w-full object-cover" />
          <Drawing key={chosen.drawing} of={chosen.drawing} class="absolute inset-0 m-auto h-[62%] w-[72%]" />
        </div>
        <section
          aria-label={chosen.name}
          class="flex w-110 shrink-0 flex-col gap-6 overflow-y-auto border-line border-l bg-night px-8 py-8 compact:w-100 compact:gap-4 compact:px-6 compact:py-5"
        >
          <header>
            <h1 class="display text-d4 compact:text-d3">{t(chosen.name)}</h1>
            <p class={cx('pt-2', connect.tone === 'idle' ? 'text-paper-2' : TEXT[connect.tone])}>
              {connect.note}
            </p>
          </header>
          {connect.problem && (
            <Note tone={connect.problem.tone} title={connect.problem.title}>
              {connect.problem.detail}
            </Note>
          )}
          <div class="flex gap-2">
            <Button
              kind="primary"
              class="h-14 flex-1 text-md"
              busy={busy}
              aria-disabled={!connect.go.can}
              title={connect.go.why ?? undefined}
              onClick={() => ask('connect.go')}
            >
              {connect.go.label}
            </Button>
            {connect.stop && (
              <Button class="h-14" onClick={() => ask('connect.stop')}>
                {connect.stop.label}
              </Button>
            )}
          </div>
          {connect.steps.length > 0 && <Steps steps={connect.steps} />}
          {!live && !busy && Options && <Options {...connect} />}
        </section>
      </div>
      <Choices
        label={t('Tipo de dron')}
        value={connect.family}
        options={FAMILIES.map((family) => family.id)}
        disabled={busy || live}
        onChange={(to) => ask('connect.family', { to })}
        class="grid h-24 shrink-0 grid-cols-5 border-line border-t bg-plate disabled:opacity-60 compact:h-18"
        each={(_, here) =>
          cx(
            'flex min-w-0 items-center gap-3 border-line border-r px-4 transition-colors last:border-0 compact:px-3',
            here
              ? 'bg-plate-3 before:absolute before:inset-x-0 before:top-[-1px] before:h-0.75 before:bg-flare'
              : 'text-paper-2 hover:bg-plate-2 hover:text-paper',
          )
        }
      >
        {(id) => {
          const family = FAMILIES.find((one) => one.id === id) ?? chosen
          return (
            <>
              {id === 'sim' ? (
                <Icon name="gamepad-2" size={34} class="compact:hidden" />
              ) : (
                <Drawing
                  of={family.drawing}
                  class="size-11 shrink-0 stroke-4 compact:hidden [&_[opacity]]:hidden"
                />
              )}
              <span class="min-w-0">
                <span class="block truncate font-semibold">{t(family.name)}</span>
                <span class="block truncate text-paper-2 text-sm compact:text-xs">{t(family.how)}</span>
              </span>
            </>
          )
        }}
      </Choices>
    </main>
  )
}
