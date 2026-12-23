import { useState } from 'preact/hooks'
import { ask, slice, useSlice } from '../bridge/client'
import { Button, Field, Segmented } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Note, Row, Section } from '../kit/layout'
import { Sure } from '../kit/overlay'
import { figure } from '../lib/format'
import { msg, t } from '../lib/t'
import { at } from './curve'
import { percent, Split } from './parts'
import { Amount, Toggle } from './Setting'
import type { Axis, FlightSetup, PadLive, Profile } from './types'

export const AXIS: Record<Axis, string> = {
  throttle: msg('Gas'),
  yaw: msg('Giro'),
  pitch: msg('Adelante y atrás'),
  roll: msg('De lado'),
}
/** Where `PadLive.sticks` keeps left up/down, left sideways, right up/down and right sideways. */
const PLACE = [1, 0, 3, 2]

/** The response the drone gets for each position of the stick, sampled by the core. */
function Curve({ flight, live, dead }: { flight: FlightSetup; live: PadLive['pad']; dead: number }) {
  const { curve, axes } = flight
  const stick = live ? (live.sticks[PLACE[axes.indexOf('roll')] ?? 0] ?? 0) : null
  const out = stick == null ? null : at(curve, stick)
  const points = curve.map((y, i) => `${(i / (curve.length - 1)) * 200},${50 - y * 46}`).join(' ')
  return (
    <figure class="grid gap-2">
      <figcaption class="flex items-baseline justify-between gap-4">
        <span class="font-semibold text-md">{t('Respuesta de la palanca')}</span>
        <span class="text-paper-3 text-sm">{t('De lado y adelante')}</span>
      </figcaption>
      <div class="relative h-64 compact:h-44 min-[1500px]:h-100">
        <svg class="size-full" viewBox="0 0 200 100" preserveAspectRatio="none" aria-hidden="true">
          <rect x={100 - dead * 100} y="0" width={dead * 200} height="100" class="fill-plate-3" />
          <path
            d="M0 50H200M100 0V100"
            class="stroke-line-2"
            fill="none"
            vector-effect="non-scaling-stroke"
          />
          <path
            d="M0 96L200 4"
            class="stroke-line-2"
            fill="none"
            stroke-dasharray="4 6"
            vector-effect="non-scaling-stroke"
          />
          <polyline
            points={points}
            class="stroke-paper"
            fill="none"
            stroke-width="2.5"
            vector-effect="non-scaling-stroke"
          />
        </svg>
        {stick != null && out != null && (
          <span
            class="absolute size-3.5 -translate-x-1/2 -translate-y-1/2 rotate-45 bg-flare"
            style={{ left: `${50 + stick * 50}%`, top: `${50 - out * 46}%` }}
          />
        )}
        <span class="absolute top-0 left-0 text-paper-3 text-sm">{t('Lo que recibe el dron')}</span>
        <span class="absolute right-0 bottom-0 text-paper-3 text-sm">{t('Palanca')}</span>
      </div>
      <p class="min-h-11 text-paper-2 tabular-nums" aria-live="off">
        {stick == null || out == null
          ? t('Conecta un mando para ver aquí dónde está la palanca.')
          : t(
              'Palanca al ~: el dron recibe ~. Zona muerta, ~.',
              percent(Math.abs(stick)),
              percent(Math.abs(out)),
              percent(dead),
            )}
      </p>
    </figure>
  )
}

/** One stick with what each of its two ways does. */
function Stick({ up, side, x, y }: { up: Axis; side: Axis; x: number | null; y: number | null }) {
  return (
    <figure class="grid justify-items-center gap-1 text-center">
      <span class="text-sm">↕ {t(AXIS[up])}</span>
      <svg class="size-28 compact:size-24" viewBox="-60 -60 120 120" aria-hidden="true">
        <circle r="52" class="stroke-line-2" fill="none" stroke-width="1.5" />
        <path d="M-52 0H52M0 -52V52" class="stroke-line" fill="none" />
        <circle
          cx={(x ?? 0) * 34}
          cy={-(y ?? 0) * 34}
          r="17"
          class="fill-plate-3 stroke-paper"
          stroke-width="1.5"
        />
      </svg>
      <span class="text-sm">↔ {t(AXIS[side])}</span>
    </figure>
  )
}

function Sticks({ flight, live }: { flight: FlightSetup; live: PadLive['pad'] }) {
  const [lv, lh, rv, rh] = flight.axes
  const [lx, ly, rx, ry] = live?.sticks ?? [null, null, null, null]
  return (
    <div class="flex flex-wrap justify-center gap-x-16 gap-y-4 py-4">
      <Stick up={lv} side={lh} x={lx} y={ly} />
      <Stick up={rv} side={rh} x={rx} y={ry} />
    </div>
  )
}

function Profiles({ flight }: { flight: FlightSetup }) {
  const [name, setName] = useState('')
  const [doomed, setDoomed] = useState<Profile | null>(null)
  const elrs = slice('flight').value.source === 'elrs'
  /** Only what the aircraft on the link will do with it. */
  const limits = (p: Profile) => {
    const battery = `${p.battery} %`
    if (elrs) return t('Velocidad ~ · avisa de la batería al ~', percent(p.gain), battery)
    const fence = [`${figure(p.height)} m`, `${figure(p.distance)} m`]
    return flight.own_rates
      ? t('Aterriza al ~ · límite ~ de alto y ~ de lejos', battery, ...fence)
      : t('Velocidad ~ · aterriza al ~ · límite ~ de alto y ~ de lejos', percent(p.gain), battery, ...fence)
  }
  const own = flight.profiles.filter((p) => p.own)
  const full = own.length >= 8 && !own.some((p) => p.name === name.trim())
  const blocked = flight.demo
    ? t('En el simulador no se guardan perfiles.')
    : full
      ? t('Ya tienes 8 perfiles. Borra uno o repite un nombre para sustituirlo.')
      : null
  return (
    <Section
      title={t('Perfiles')}
      note={
        elrs
          ? t(
              'Un perfil guarda también los límites de seguridad, pero con ELRS no actúan: ni geocerca ni aterrizaje por batería.',
            )
          : t('Un perfil guarda la velocidad, la suavidad, la zona muerta y los límites de seguridad.')
      }
    >
      <ul id="profiles">
        {flight.profiles.map((p) => (
          <li key={p.id} class="flex min-h-16 items-center gap-3 border-line border-b py-2">
            <div class="min-w-0 flex-1">
              <div class="truncate font-medium" title={p.name}>
                {p.name}
              </div>
              <div class="text-paper-2 text-sm tabular-nums">{limits(p)}</div>
            </div>
            {p.current ? (
              <span class="flex items-center gap-2 px-2 text-mint text-sm">
                <Icon name="check" size={18} />
                {t('En uso')}
              </span>
            ) : (
              <Button onClick={() => ask('profile.apply', { name: p.id })}>{t('Usar')}</Button>
            )}
            {own.length > 0 && (
              <span class="w-11">
                {p.own && (
                  <Button
                    kind="quiet"
                    icon="trash-2"
                    label={t('Borrar el perfil ~', p.name)}
                    disabled={flight.demo}
                    onClick={() => setDoomed(p)}
                  />
                )}
              </span>
            )}
          </li>
        ))}
      </ul>
      <form
        class="flex flex-wrap items-end gap-2 pt-4"
        onSubmit={(event) => {
          event.preventDefault()
          if (!name.trim() || blocked) return
          ask('profile.save', { name: name.trim() })
          setName('')
        }}
      >
        <Field
          class="min-w-60 flex-1"
          label={t('Guardar los ajustes de ahora como perfil')}
          placeholder={t('Nombre del perfil')}
          value={name}
          maxLength={40}
          onInput={setName}
        />
        <Button
          icon="save"
          disabled={!name.trim() || !!blocked}
          onClick={() => {
            ask('profile.save', { name: name.trim() })
            setName('')
          }}
        >
          {t('Guardar')}
        </Button>
      </form>
      {blocked && <p class="pt-2 text-paper-3 text-sm">{blocked}</p>}
      {doomed && (
        <Sure
          title={t('¿Borrar el perfil ~?', doomed.name)}
          yes={t('Borrar el perfil')}
          onClose={() => setDoomed(null)}
          onYes={() => ask('profile.delete', { name: doomed.id })}
        >
          <p>{t('Tus ajustes de ahora no cambian.')}</p>
        </Sure>
      )}
    </Section>
  )
}

export default function Flight() {
  const flight = useSlice('flight_setup')
  const settings = useSlice('settings')
  const live = useSlice('pad_live')?.pad ?? null
  if (!flight || !settings) return null
  const { mode, deadzone } = settings.values
  const { source } = slice('flight').value
  return (
    <Split moment={<Curve flight={flight} live={live} dead={deadzone} />}>
      <Section
        title={t('Respuesta')}
        note={
          flight.own_rates
            ? source === 'sim' || source === 'clip'
              ? t('Este Meteor75 del simulador vuela con sus propias velocidades.')
              : t('Con MAVLink, la velocidad y la suavidad las decide el autopiloto.')
            : source === 'elrs'
              ? t('Con ELRS, el gas se queda donde está al centrar la palanca: la altura la llevas tú.')
              : undefined
        }
      >
        {!flight.own_rates && (
          <>
            <Amount of="gain" title={t('Velocidad máxima')} format={percent} />
            <Amount of="expo" title={t('Suavidad en el centro')} format={percent} />
          </>
        )}
        <Amount
          of="deadzone"
          title={t('Zona muerta')}
          detail={t('Cuánto se mueve la palanca sin que pase nada.')}
          format={percent}
        />
      </Section>
      <Section title={t('Palancas')}>
        <Row
          id="mode"
          title={t('Modo de las palancas')}
          detail={t('El modo 2 es el habitual: gas a la izquierda.')}
        >
          <Segmented
            label={t('Modo de las palancas')}
            value={mode === 1 ? '1' : '2'}
            options={[
              { value: '1', label: t('Modo 1') },
              { value: '2', label: t('Modo 2') },
            ]}
            onChange={(value) => ask('settings.set', { key: 'mode', value: Number(value) })}
          />
        </Row>
        <Sticks flight={flight} live={live} />
        <Toggle of="invert_throttle" title={t('Invertir el gas')} />
        <Toggle of="invert_yaw" title={t('Invertir el giro')} />
        <Toggle of="invert_pitch" title={t('Invertir adelante y atrás')} />
        <Toggle of="invert_roll" title={t('Invertir de lado')} />
      </Section>
      {flight.demo && (
        <div class="pt-6">
          <Note title={t('Estás en el simulador')}>{t('Lo que cambies aquí dura hasta que salgas.')}</Note>
        </div>
      )}
      <Profiles flight={flight} />
      {(source === 'elrs' || source === 'mavlink') && (
        <p class="pt-4 text-paper-3 text-sm">
          {t('El modo y las inversiones se aplican al volver a activar los mandos.')}
        </p>
      )}
    </Split>
  )
}
