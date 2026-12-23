import { ask, slice } from '../bridge/client'
import { Button } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { TEXT } from '../kit/layout'
import { Dialog } from '../kit/overlay'
import { clock, cx } from '../lib/format'
import { t } from '../lib/t'

/** The simulator, paused. The core owns it: Esc and B also go on. */
export function Pause() {
  const practice = slice('practice').value
  if (!practice?.paused) return null
  return (
    <Dialog title={t('En pausa')}>
      <p>{practice.scene}</p>
      <div class="grid grid-cols-2 gap-2 text-paper">
        <Button
          kind="primary"
          icon="play"
          class="col-span-full h-14 text-md"
          autofocus
          onClick={() => ask('sim.resume')}
        >
          {t('Continuar')}
        </Button>
        {practice.clip ? (
          <Button icon="gamepad-2" onClick={() => ask('sim.fpv')}>
            {t('Volver al simulador')}
          </Button>
        ) : (
          <>
            <Button icon="rotate-ccw" onClick={() => ask('sim.restart')}>
              {t('Empezar de nuevo')}
            </Button>
            <Button icon="plane-takeoff" onClick={() => ask('sim.landed')}>
              {t('Empezar en tierra')}
            </Button>
            <Button icon="locate" onClick={() => ask('sim.clearing')}>
              {t('Volver al claro')}
            </Button>
            <Button icon="scan-eye" onClick={() => ask('sim.clips')}>
              {t('Ejemplos de visión')}
            </Button>
            <Button icon="settings-2" onClick={() => ask('page', { to: 'connect', at: 'sim' })}>
              {t('Dron y ajustes')}
            </Button>
          </>
        )}
        <Button kind="quiet" icon="log-out" onClick={() => ask('sim.exit')}>
          {t('Salir del simulador')}
        </Button>
      </div>
    </Dialog>
  )
}

/** The bar of a recorded clip, a guided manoeuvre or a manual exercise. */
export function PracticeBar() {
  const practice = slice('practice').value
  if (!practice) return null
  const { clip, lesson, drill, crashed } = practice
  if (crashed)
    return (
      <Plate label={t('El dron ha chocado')}>
        <strong class="min-w-0 flex-1 truncate pl-3 font-semibold">{t('El dron ha chocado')}</strong>
        <Button kind="primary" icon="locate" onClick={() => ask('sim.clearing')}>
          {t('Volver al claro')}
        </Button>
      </Plate>
    )
  if (clip)
    return (
      <Plate label={t('Vídeo de ejemplo')}>
        <Button
          kind="quiet"
          icon={clip.paused ? 'play' : 'pause'}
          label={clip.paused ? t('Reproducir') : t('Pausar')}
          onClick={() => ask('clip.pause', { on: !clip.paused })}
        />
        {clip.chapters.map((chapter, i) => (
          <button
            key={chapter}
            type="button"
            aria-current={i === clip.chapter ? 'true' : undefined}
            onClick={() => ask('clip.chapter', { to: i })}
            class={cx(
              'h-11 min-w-0 truncate border-b-2 px-3 font-medium text-sm tight:px-2',
              i === clip.chapter
                ? 'border-flare text-paper'
                : 'border-transparent text-paper-2 hover:text-paper',
            )}
          >
            {chapter}
          </button>
        ))}
        <span class="mr-auto whitespace-nowrap pl-1 text-paper-2 text-sm tabular-nums">
          {clock(clip.at)}
          {clip.length != null && <span class="tight:hidden"> / {clock(clip.length)}</span>}
        </span>
        <Button title={t('Volver al simulador')} onClick={() => ask('sim.fpv')}>
          <Icon name="gamepad-2" class="hidden compact:block" />
          <span class="compact:sr-only">{t('Volver al simulador')}</span>
        </Button>
      </Plate>
    )
  if (lesson)
    return (
      <Plate label={lesson.title}>
        <p class="min-w-0 flex-1 pl-3">
          <strong class="block truncate font-semibold">{lesson.title}</strong>
          <span class="block truncate text-paper-2 text-sm">
            <span class={TEXT[lesson.tone]}>{lesson.status}</span> {lesson.detail}
          </span>
        </p>
        {lesson.state === 'ready' && (
          <Button kind="quiet" onClick={() => ask('lesson.cancel')}>
            {t('Cancelar')}
          </Button>
        )}
        {lesson.state === 'ready' && lesson.start && (
          <Button
            kind="primary"
            icon="play"
            aria-disabled={!lesson.start.can}
            title={lesson.start.why ?? undefined}
            onClick={() => ask('lesson.start')}
          >
            {lesson.start.label}
          </Button>
        )}
        {lesson.state === 'running' && (
          <>
            <Button kind="quiet" onClick={() => ask('lesson.lose')}>
              {t('Perder la referencia')}
            </Button>
            <Button icon="hand" onClick={() => ask('lesson.stop')}>
              {t('Tomar el mando')}
            </Button>
          </>
        )}
        {lesson.state === 'ended' && (
          <>
            <Button kind="quiet" onClick={() => ask('lesson.close')}>
              {t('Cerrar')}
            </Button>
            <Button icon="play" onClick={() => ask('lesson.review')}>
              {t('Repasar')}
            </Button>
          </>
        )}
      </Plate>
    )
  if (drill)
    return (
      <Plate label={drill.label}>
        <div class="grid min-w-0 flex-1 gap-2 px-3 py-1">
          <p class="flex items-baseline justify-between gap-4 compact:grid compact:gap-0">
            <strong class="truncate font-semibold">{drill.label}</strong>
            <span class="truncate text-paper-2 text-sm tabular-nums">{drill.detail}</span>
          </p>
          <div class="grid grid-cols-3 gap-1" aria-hidden="true">
            {[0, 1, 2].map((step) => (
              <span key={step} class="h-1 bg-plate-3">
                <span
                  class={cx('block h-full', step < drill.step ? 'bg-mint' : 'bg-paper')}
                  style={{ width: `${Math.min(1, Math.max(0, drill.progress * 3 - step)) * 100}%` }}
                />
              </span>
            ))}
          </div>
        </div>
        <span class="w-12 text-right font-medium tabular-nums">{drill.time}</span>
        <Button kind="quiet" onClick={() => ask('drill.close')}>
          {drill.done ? t('Cerrar') : t('Cancelar')}
        </Button>
      </Plate>
    )
  return null
}

function Plate({ label, children }: { label: string; children: preact.ComponentChildren }) {
  return (
    <section
      aria-label={label}
      class="cut edge absolute bottom-14 left-1/2 z-10 flex w-[min(620px,calc(100vw-440px))] min-w-100 -translate-x-1/2 items-center gap-2 bg-plate p-2 compact:bottom-13 compact:w-[min(620px,calc(100vw-340px))] tight:w-[calc(100vw-232px)]"
    >
      {children}
    </section>
  )
}
