import { ask, slice } from '../bridge/client'
import type { Notice, Tone } from '../bridge/types'
import { Button } from '../kit/controls'
import { Icon, type IconName } from '../kit/Icon'
import { FILL, TEXT } from '../kit/layout'
import { Dialog } from '../kit/overlay'
import { cx } from '../lib/format'
import { t } from '../lib/t'

const ICON: Record<Tone, IconName> = {
  ok: 'circle-check',
  info: 'info',
  warn: 'triangle-alert',
  danger: 'octagon-alert',
  idle: 'info',
}

/** The one thing to know now. Its colour fills the plate only when there is something to do. */
export function Banner({ notice }: { notice: Notice }) {
  const loud = notice.tone === 'danger' || notice.tone === 'warn'
  return (
    <div
      role={notice.tone === 'danger' ? 'alert' : 'status'}
      class={cx(
        'cut cut-8 flex min-h-12 items-center gap-3.5 px-4.5 py-2',
        notice.tone === 'danger' && 'bg-red-solid text-paper',
        notice.tone === 'warn' && 'bg-amber text-ink',
        !loud && 'edge bg-plate',
      )}
    >
      <Icon name={ICON[notice.tone]} class={loud ? undefined : TEXT[notice.tone]} />
      <p class="min-w-0 text-balance">
        <strong class="font-semibold">{notice.title}</strong>
        {notice.detail && <span class={cx('ml-3', !loud && 'text-paper-2')}>{notice.detail}</span>}
      </p>
    </div>
  )
}

function Small({ notice }: { notice: Notice }) {
  return (
    <div
      role="status"
      class="cut cut-8 edge flex min-h-10 items-center gap-3 bg-plate py-1.5 pr-4 pl-4.5 text-sm"
    >
      <span class={cx('size-1.75 shrink-0 rotate-45', FILL[notice.tone])} aria-hidden="true" />
      <p class="min-w-0">
        <strong class="font-medium">{notice.title}</strong>
        {notice.detail && <span class="ml-2.5 text-paper-2">{notice.detail}</span>}
      </p>
    </div>
  )
}

export function AlertLane({ class: cls }: { class?: string }) {
  const { main, second, toasts } = slice('alerts').value
  return (
    <div
      class={cx('pointer-events-none absolute z-30 grid justify-items-center gap-2', cls)}
      aria-live="polite"
    >
      {main && <Banner notice={main} />}
      {second && <Small notice={second} />}
      {toasts.map((toast) => (
        <Small key={toast.id} notice={toast} />
      ))}
    </div>
  )
}

/** Flight orders that need a yes. The core opens and closes them, and rechecks before obeying. */
export function FlightConfirm() {
  const confirm = slice('confirm').value
  if (!confirm) return null
  const answer = (yes: boolean) => ask('confirm', { id: confirm.id, yes })
  return (
    <Dialog
      key={confirm.id}
      title={confirm.title}
      actions={
        <>
          {/* Enter or A pressed for something else must not become a flight order. */}
          <Button autofocus onClick={() => answer(false)}>
            {confirm.no}
          </Button>
          <Button
            kind={confirm.tone === 'danger' ? 'danger' : 'primary'}
            disabled={confirm.keyCheck === 'waiting'}
            onClick={() => answer(true)}
          >
            {confirm.yes}
          </Button>
        </>
      }
    >
      {confirm.body && <p>{confirm.body}</p>}
      {confirm.points.length > 0 && (
        <ul class="grid gap-2">
          {confirm.points.map((point) => (
            <li key={point} class="flex gap-3">
              <span class="mt-2 size-1.75 shrink-0 rotate-45 bg-paper-3" aria-hidden="true" />
              {point}
            </li>
          ))}
        </ul>
      )}
      {confirm.keyCheck && (
        <p class="flex items-center gap-3 font-medium text-paper">
          <Icon name={confirm.keyCheck === 'done' ? 'circle-check' : 'keyboard'} />
          {confirm.keyCheck === 'done'
            ? t('Teclado comprobado')
            : t('Pulsa T para comprobar que el teclado responde')}
        </p>
      )}
    </Dialog>
  )
}
