import { useState } from 'preact/hooks'
import { ask, slice, useSlice } from '../bridge/client'
import { Button, Segmented, Select } from '../kit/controls'
import { Note, Row, Section } from '../kit/layout'
import { Progress } from '../kit/lists'
import { Sure, useLayer } from '../kit/overlay'
import { cx } from '../lib/format'
import { msg, t } from '../lib/t'
import { AXIS } from './Flight'
import { Gamepad } from './Gamepad'
import { Cap } from './parts'
import { PAD_NOTE } from './shortcuts'
import type { Axes, Control, PadLive, PadSetup, WizardStep } from './types'

const CAPS: Record<Control, string> = {
  a: 'A',
  b: 'B',
  x: 'X',
  y: 'Y',
  back: msg('Vista'),
  start: msg('Menú'),
  lb: 'LB',
  rb: 'RB',
  ls: 'L3',
  rs: 'R3',
  up: '↑',
  down: '↓',
  left: '←',
  right: '→',
}

/** What each control does in flight, in the two columns beside the drawing. */
const LEFT: { caps: Control[]; does: string }[] = [
  { caps: ['lb'], does: msg('Bajar la cámara') },
  { caps: ['back'], does: msg('Aterrizar ya (mantener 1 s)') },
  { caps: ['up', 'down', 'left', 'right'], does: msg('Moverse por los menús') },
]
const RIGHT: { caps: Control[]; does: string }[] = [
  { caps: ['rb'], does: msg('Subir la cámara') },
  { caps: ['y'], does: msg('Despegar') },
  { caps: ['b'], does: msg('Aterrizar · volver') },
  { caps: ['a'], does: msg('Foto · elegir') },
  { caps: ['x'], does: msg('Grabar vídeo') },
  { caps: ['start'], does: msg('Modo sport') },
]

function Legend({ rows, held, stick }: { rows: typeof LEFT; held: Control[]; stick: string }) {
  return (
    <ul class="grid content-start gap-1">
      <li class="flex min-h-9 items-center gap-3 px-2">
        <Cap>{t('Palanca')}</Cap>
        <span class="min-w-0 text-sm">{stick}</span>
      </li>
      {rows.map((row) => {
        const lit = row.caps.some((cap) => held.includes(cap))
        return (
          <li
            key={row.does}
            class={cx('cut cut-6 flex min-h-9 items-center gap-3 px-2', lit && 'bg-plate-3')}
          >
            <span class="flex shrink-0 gap-0.5">
              {row.caps.map((cap) => (
                <Cap key={cap} lit={held.includes(cap)}>
                  {t(CAPS[cap])}
                </Cap>
              ))}
            </span>
            <span class="min-w-0 text-sm">{t(row.does)}</span>
          </li>
        )
      })}
    </ul>
  )
}

function Moment({ pad, live, axes }: { pad: PadSetup; live: PadLive['pad']; axes: Axes }) {
  const held = live?.held ?? []
  const [lv, lh, rv, rh] = axes
  const sides = (up: string, side: string) =>
    `↕ ${t(AXIS[up as keyof typeof AXIS])} · ↔ ${t(AXIS[side as keyof typeof AXIS])}`
  return (
    <div class="grid grid-cols-2 gap-x-6 gap-y-3 pt-6 compact:pt-4 min-[1500px]:grid-cols-[1fr_minmax(0,420px)_1fr]">
      <Gamepad
        class={cx(
          'col-span-2 mx-auto w-full max-w-100 compact:max-w-90 min-[1500px]:order-2 min-[1500px]:col-span-1 min-[1500px]:max-w-110',
          !live && 'text-paper-3',
        )}
        sticks={live?.sticks ?? null}
        triggers={live?.triggers ?? [0, 0]}
        held={held}
        seen={pad.check?.seen}
      />
      <div class="grid content-start min-[1500px]:order-1 min-[1500px]:content-center">
        <Legend rows={LEFT} held={held} stick={sides(lv, lh)} />
      </div>
      <div class="grid content-start min-[1500px]:order-3 min-[1500px]:content-center">
        <Legend rows={RIGHT} held={held} stick={sides(rv, rh)} />
      </div>
    </div>
  )
}

/** The assistant that learns a controller: one thing to do at a time, on the same drawing. */
function Assistant({ step, live }: { step: WizardStep; live: PadLive['pad'] }) {
  const done = step.step === step.total - 1
  const send = (todo: 'next' | 'restart' | 'cancel' | 'save') => ask('pad.wizard', { do: todo })
  useLayer(() => send('cancel'))
  const calibrating = step.step === 0
  return (
    <div class="mx-auto grid max-w-190 gap-4 pt-6 compact:gap-3 compact:pt-4">
      <Progress
        label={t('Enseñando a ~', step.name)}
        detail={t('Paso ~ de ~', step.step + 1, step.total)}
        value={step.step / (step.total - 1)}
      />
      <h2 class="display min-h-17 text-d2 compact:text-d1" aria-live="polite">
        {step.prompt}
      </h2>
      <Gamepad
        class="mx-auto w-full max-w-120 compact:max-w-90"
        sticks={done ? step.sticks : null}
        triggers={[0, 0]}
        held={done ? (step.held ?? []) : []}
        ask={step.control}
        askStick={step.stick}
      />
      <p class="min-h-6 text-center text-paper-2 text-sm">
        {calibrating
          ? t('Ejes vistos: ~ de 4', step.seen)
          : done
            ? live
              ? t(
                  'Lo que ves aquí es lo que entenderá Cometa. Con el Neo, un gas sin muelle mantiene la altura a media carrera.',
                )
              : null
            : step.control
              ? t('Si tu mando no lo tiene, omítelo.')
              : null}
      </p>
      <div class="flex flex-wrap justify-center gap-2">
        <Button kind="quiet" onClick={() => send('cancel')}>
          {t('Cancelar')}
        </Button>
        {!calibrating && (
          <Button kind="quiet" icon="rotate-ccw" onClick={() => send('restart')}>
            {t('Empezar de nuevo')}
          </Button>
        )}
        {done ? (
          <Button kind="primary" icon="save" onClick={() => send('save')}>
            {t('Guardar asignación')}
          </Button>
        ) : calibrating ? (
          <Button kind="primary" disabled={!step.advance} onClick={() => send('next')}>
            {t('Siguiente')}
          </Button>
        ) : (
          step.control && (
            <Button icon="skip-forward" onClick={() => send('next')}>
              {t('Omitir')}
            </Button>
          )
        )}
      </div>
    </div>
  )
}

export default function Pad() {
  const pad = useSlice('pad')
  const live = useSlice('pad_live')?.pad ?? null
  const [forget, setForget] = useState(false)
  if (!pad) return null
  if (pad.wizard) return <Assistant step={pad.wizard} live={live} />
  const active = pad.pads.find((p) => p.active)
  const { check } = pad
  const unknown = pad.profile === 'unknown'
  return (
    <div class="max-w-260">
      <Moment pad={pad} live={live} axes={pad.axes} />
      <p class="pt-4 text-paper-3 text-sm">{t(PAD_NOTE)}</p>
      {check && (
        <div class="pt-4" aria-live="polite">
          <Progress
            label={
              check.complete
                ? t('Todo responde')
                : t('Pulsa cada botón y lleva las palancas y gatillos a sus topes')
            }
            detail={t('Vistos: ~ de ~', check.seen.length, check.total)}
            value={check.seen.length / check.total}
          />
          {check.complete && !check.neutral && (
            <p class="text-amber text-sm">{t('Suéltalo todo: las palancas tienen que volver al centro.')}</p>
          )}
        </div>
      )}
      <div class="grid gap-2 pt-4">
        {pad.steam && (
          <Note
            tone="warn"
            title={t('~ puede estar quedándose con el mando', pad.steam)}
            action={<Button onClick={() => ask('pad.steam')}>{t('Cerrar ~', pad.steam)}</Button>}
          />
        )}
        {pad.mute && (
          <Note tone="danger" title={t('El mando no envía nada')}>
            {t('Lo tiene otro programa (Legion Space, Steam o un modo de escritorio). Ciérralo.')}
          </Note>
        )}
        {!active && (
          <Note tone="idle" title={t('No hay ningún mando')}>
            {t('Conéctalo por USB o Bluetooth. Mientras tanto puedes volar con el teclado.')}
          </Note>
        )}
        {pad.windows && (
          <Note tone="idle" title="Legion Go">
            {t(
              'Mantén Legion L + RB 1 s (modo X-input) y pon en OFF el interruptor FPS del mando derecho. Los botones traseros y la rueda no llegan a Cometa: asígnalos a teclas en Legion Space.',
            )}
          </Note>
        )}
      </div>
      <Section title={t('Con qué vuelas')}>
        <Row
          id="input_source"
          title={t('Mando o teclado')}
          detail={
            pad.switch ??
            (pad.source === 'keyboard' && slice('flight').value.source !== 'sim'
              ? t('El teclado usa WASD y las flechas. Los botones del mando no despegan ni aterrizan.')
              : t('El teclado usa WASD y las flechas.'))
          }
          tone={pad.switch ? 'warn' : undefined}
        >
          <Segmented
            label={t('Mando o teclado')}
            value={pad.source}
            options={[
              {
                value: 'pad',
                label: t('Mando'),
                icon: 'gamepad-2',
                disabled: !!pad.switch && pad.source !== 'pad',
              },
              {
                value: 'keyboard',
                label: t('Teclado'),
                icon: 'keyboard',
                disabled: !!pad.switch && pad.source !== 'keyboard',
              },
            ]}
            onChange={(to) => ask('pad.source', { to })}
          />
        </Row>
        {pad.pads.length > 1 && (
          <Row id="pad_select" title={t('Qué mando')} detail={pad.linked ?? undefined} wide>
            <Select
              label={t('Qué mando')}
              disabled={!!pad.linked}
              value={String(active?.slot ?? '')}
              options={pad.pads.map((p) => ({
                value: String(p.slot ?? ''),
                label: p.name,
                disabled: p.slot == null,
              }))}
              onChange={(slot) => ask('pad.select', { slot: Number(slot) })}
            />
          </Row>
        )}
      </Section>
      {active && (
        <Section title={t('Este mando')}>
          <Row
            id="pad_check"
            title={t('Comprobar que todo responde')}
            detail={
              pad.can_check.why ??
              t('Cada control se enciende en el dibujo al verlo. Con el mando, pulsa B dos veces para salir.')
            }
          >
            <Button
              kind={unknown ? 'plain' : 'primary'}
              icon={check ? 'x' : 'list-checks'}
              disabled={!check && !pad.can_check.can}
              onClick={() => ask('pad.check', { on: !check })}
            >
              {check ? t('Dejar de comprobar') : t('Comprobar')}
            </Button>
          </Row>
          <Row
            id="pad_wizard"
            title={active.name}
            detail={
              pad.can_wizard.why ??
              (pad.profile === 'custom'
                ? t('Con tu asignación guardada.')
                : unknown
                  ? t('Mando no reconocido: enséñale cuál es cada botón.')
                  : t('Reconocido. Enséñale tus botones solo si algo no coincide.'))
            }
            tone={unknown ? 'warn' : undefined}
          >
            {pad.profile === 'custom' && (
              <Button kind="quiet" icon="trash-2" disabled={!!pad.linked} onClick={() => setForget(true)}>
                {t('Borrar')}
              </Button>
            )}
            <Button
              kind={unknown ? 'primary' : 'plain'}
              disabled={!pad.can_wizard.can}
              onClick={() => ask('pad.wizard', { do: 'start' })}
            >
              {pad.can_wizard.label}
            </Button>
          </Row>
          <Row id="rumble" title={t('Vibración')}>
            <Button icon="vibrate" onClick={() => ask('pad.rumble')}>
              {t('Probar')}
            </Button>
          </Row>
        </Section>
      )}
      {forget && (
        <Sure
          title={t('¿Borrar tu asignación?')}
          yes={t('Borrar la asignación')}
          onClose={() => setForget(false)}
          onYes={() => ask('pad.forget')}
        >
          <p>
            {t('El mando vuelve a la asignación estándar. Tendrás que enseñársela otra vez si la quieres.')}
          </p>
        </Sure>
      )}
    </div>
  )
}
