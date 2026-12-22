import { useEffect, useRef } from 'preact/hooks'
import { useSlice } from '../bridge/client'
import './types'
import { show } from './host'

/** The simulated world, over the core's own picture of it while the page draws. */
export function World({ onShow }: { onShow: () => void }) {
  const scene = useSlice('scene')
  // Asked for while on screen; the drawing loop reads it, not this component.
  useSlice('pose')
  const box = useRef<HTMLDivElement>(null)
  const on = !!scene
  // biome-ignore lint/correctness/useExhaustiveDependencies: `onShow` only matters when the canvas arrives.
  useEffect(() => {
    if (!on || !box.current) return
    onShow()
    return show(box.current)
  }, [on])
  return <div ref={box} class="pointer-events-none absolute inset-0" />
}
