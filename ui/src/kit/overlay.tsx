import type { ComponentChildren } from 'preact'
import { useEffect, useRef } from 'preact/hooks'
import { cx } from '../lib/format'

/** Layers opened by the page itself. Esc closes the last one before it reaches the core. */
const layers: (() => void)[] = []
export function closeLayer(): boolean {
  const close = layers.at(-1)
  close?.()
  return !!close
}

/**
 * Modal over everything. With `onClose`, Esc closes it here; without it, the
 * core owns it (flight confirmations) and also decides what Esc does.
 */
export function Dialog({
  title,
  children,
  actions,
  onClose,
  wide,
}: {
  title: string
  children?: ComponentChildren
  actions?: ComponentChildren
  onClose?: () => void
  wide?: boolean
}) {
  const ref = useRef<HTMLDialogElement>(null)
  const close = useRef(onClose)
  close.current = onClose
  useEffect(() => {
    ref.current?.showModal()
    if (!close.current) return
    const layer = () => close.current?.()
    layers.push(layer)
    return () => void layers.splice(layers.indexOf(layer), 1)
  }, [])
  return (
    <dialog ref={ref} aria-label={title} onCancel={(event) => event.preventDefault()}>
      <div
        class={cx(
          'cut cut-16 edge flex max-h-[calc(100vh-48px)] w-[calc(100vw-48px)] flex-col bg-plate',
          wide ? 'max-w-180' : 'max-w-120',
        )}
      >
        <h2 class="display shrink-0 px-7 pt-6 text-d2">{title}</h2>
        <div class="grid min-h-0 gap-4 overflow-y-auto px-7 pt-3 pb-1 text-paper-2">{children}</div>
        <div class="flex shrink-0 flex-wrap justify-end gap-2 px-7 pt-5 pb-6">{actions}</div>
      </div>
    </dialog>
  )
}

/** A panel that opens from a button and closes with Esc or by pressing outside. */
export function Popover({
  onClose,
  label,
  class: cls,
  children,
}: {
  onClose: () => void
  label: string
  class?: string
  children: ComponentChildren
}) {
  const ref = useRef<HTMLDivElement>(null)
  const close = useRef(onClose)
  close.current = onClose
  useEffect(() => {
    const layer = () => close.current()
    const outside = (event: PointerEvent) => {
      const at = event.target as Node
      // The opener toggles by itself.
      if (!ref.current?.contains(at) && !ref.current?.parentElement?.contains(at)) layer()
    }
    layers.push(layer)
    addEventListener('pointerdown', outside, true)
    return () => {
      layers.splice(layers.indexOf(layer), 1)
      removeEventListener('pointerdown', outside, true)
    }
  }, [])
  return (
    <div ref={ref} role="dialog" aria-label={label} class={cx('cut edge absolute z-20 bg-plate', cls)}>
      {children}
    </div>
  )
}
