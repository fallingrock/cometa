import type { ComponentChildren } from 'preact'
import { cx, figure } from '../lib/format'

export const percent = (share: number) => `${figure(share * 100)} %`

/**
 * What the page is about, drawn large, beside its controls. Below 1500 px it
 * goes on top; above, it stays in sight on the right while the controls scroll.
 */
export function Split({ moment, children }: { moment: ComponentChildren; children: ComponentChildren }) {
  return (
    <div class="flex flex-col gap-2 pt-6 compact:pt-4 min-[1500px]:flex-row-reverse min-[1500px]:items-start min-[1500px]:justify-end min-[1500px]:gap-10">
      <div class="min-w-0 max-w-190 min-[1500px]:sticky min-[1500px]:top-6 min-[1500px]:max-w-220 min-[1500px]:flex-1">
        {moment}
      </div>
      <div class="min-w-0 max-w-190 min-[1500px]:w-160 min-[1500px]:shrink-0">{children}</div>
    </div>
  )
}

/** A key of the keyboard or a button of the controller, drawn. */
export function Cap({ children, lit }: { children: ComponentChildren; lit?: boolean }) {
  return (
    <kbd
      class={cx(
        'cut cut-6 inline-flex h-7 min-w-8 shrink-0 items-center justify-center whitespace-nowrap px-2 font-medium font-sans text-sm',
        lit ? 'bg-paper text-ink' : 'edge bg-plate-2',
      )}
    >
      {children}
    </kbd>
  )
}
