import { cx } from '../lib/format'
import type { Step } from './types'

/** The way to the aircraft, on the thread: what is done is Flare, what is left is a thin line. */
export function Steps({ steps }: { steps: Step[] }) {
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
