import { ask, slice } from '../bridge/client'
import type { Part } from '../bridge/types'
import { INSET } from '../bridge/video'
import { Button } from '../kit/controls'
import { Num } from '../kit/Num'
import { clock, cx, figure } from '../lib/format'
import { t } from '../lib/t'
import { AlertLane } from './Alerts'
import { Heading } from './Heading'
import { Horizon } from './Horizon'
import { MiniMap } from './MiniMap'
import { Pause, PracticeBar } from './Practice'
import { LeftRail, RightRail } from './Rails'
import { Stage, Video } from './Stage'
import { Strip } from './Strip'
import { Topbar } from './Topbar'

/** The second camera of a dual setup. */
function Inset({ label }: { label: string }) {
  return (
    <figure class="cut edge absolute bottom-12 left-3 z-10 h-50 w-88 bg-night compact:bottom-9 compact:h-34 compact:w-60">
      <Video channel={INSET} fill />
      <figcaption class="absolute top-0 right-0 bg-night px-2 text-xs">{label}</figcaption>
    </figure>
  )
}

/** No picture: say what is missing, not only that it is missing. */
function NoPicture({ title, detail }: { title: string; detail: string }) {
  return (
    <div class="absolute inset-x-48 bottom-24 grid justify-items-center gap-2 text-center compact:inset-x-40 compact:bottom-16">
      <h2 class="display on-video text-d2">{title}</h2>
      {detail && <p class="on-video max-w-120 text-paper-2">{detail}</p>}
    </div>
  )
}

/** F8: the picture, and only the instruments the pilot chose. */
function Viewer({ parts }: { parts: Part[] }) {
  const motion = slice('motion').value
  const flight = slice('flight').value
  const has = (part: Part) => parts.includes(part)
  const corner = 'on-video absolute grid gap-1'
  return (
    <>
      {has('heading') && (
        <div class="absolute top-3 left-1/2 -translate-x-1/2">
          <Heading />
        </div>
      )}
      <div class={cx(corner, 'bottom-6 left-8 grid-flow-col items-end gap-10')}>
        {has('height') && <Big value={figure(motion.height, 1)} unit="m" label={flight.heightLabel} />}
        {has('speed') && <Big value={figure(motion.speed, 1)} unit="km/h" label={t('Velocidad')} />}
        {has('summary') && <Big value={figure(motion.distance)} unit="m" label={t('Distancia')} />}
      </div>
      <div class={cx(corner, 'top-5 right-8 grid-flow-col items-center gap-6 text-right')}>
        {has('link') && flight.link.age && (
          <span class="font-medium tabular-nums">
            {t('Enlace')} {flight.link.age}
          </span>
        )}
        {has('summary') && flight.airborne != null && (
          <span class="font-medium tabular-nums">{clock(flight.airborne)}</span>
        )}
        {has('battery') && flight.battery && (
          <Num
            value={
              flight.battery.percent != null
                ? `${figure(flight.battery.percent)} %`
                : `${figure(flight.battery.volts, 2)} V`
            }
            class="text-d2"
          />
        )}
      </div>
      {has('map') && <MiniMap class="right-8 bottom-6" />}
      <div class="absolute top-3 left-3 opacity-0 transition-opacity focus-within:opacity-100 hover:opacity-100">
        <Button icon="minimize" onClick={() => ask('viewer')}>
          {t('Salir del visor')}
        </Button>
      </div>
    </>
  )
}

function Big({ value, unit, label }: { value: string; unit: string; label: string }) {
  return (
    <span class="grid">
      <span class="font-medium text-sm">{label}</span>
      <span class="flex items-baseline gap-1.5">
        <Num value={value} class="text-d3" />
        <span class="font-medium">{unit}</span>
      </span>
    </span>
  )
}

export function Cockpit() {
  const view = slice('view').value
  const picture = slice('picture').value
  const lane = 'top-19 left-1/2 w-max max-w-[min(720px,calc(100vw-250px))] -translate-x-1/2'
  if (view.viewer)
    return (
      <main class="relative h-full overflow-hidden bg-night">
        <Stage>{view.parts.includes('horizon') && <Horizon />}</Stage>
        {!picture.live && <NoPicture title={picture.title} detail={picture.detail} />}
        <Viewer parts={view.parts} />
        <AlertLane class={lane} />
      </main>
    )
  return (
    <main class="flex h-full flex-col bg-night">
      <div class="relative min-h-0 flex-1 overflow-hidden">
        <Stage>{view.hud && <Horizon />}</Stage>
        {!picture.live && <NoPicture title={picture.title} detail={picture.detail} />}
        {picture.credit && (
          <span class="on-video absolute bottom-10 left-3.5 text-xs compact:bottom-8">{picture.credit}</span>
        )}
        {picture.inset && <Inset label={picture.inset.label} />}
        <Topbar />
        <LeftRail />
        <RightRail />
        {view.hud && <MiniMap class="right-3 bottom-12 compact:bottom-9" />}
        <PracticeBar />
        <AlertLane class={lane} />
        <Pause />
      </div>
      <Strip />
    </main>
  )
}
