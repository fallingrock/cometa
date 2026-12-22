import type { ComponentChildren } from 'preact'
import { useEffect, useRef, useState } from 'preact/hooks'
import { slice } from '../bridge/client'
import type { Box } from '../bridge/types'
import { MAIN, playVideo } from '../bridge/video'
import { cx } from '../lib/format'

/** A picture from the core. It keeps its shape: `fill` crops, otherwise it shows whole. */
export function Video({
  channel,
  fill,
  children,
  class: cls,
}: {
  channel: number
  fill?: boolean
  /** Drawn over the picture, in its own coordinates. */
  children?: ComponentChildren
  class?: string
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const [ratio, setRatio] = useState(16 / 9)
  useEffect(() => {
    if (!canvas.current) return
    return playVideo(canvas.current, channel, (w, h) => setRatio(w / h))
  }, [channel])
  return (
    <div class={cx('@container-size absolute inset-0 overflow-hidden', cls)}>
      <div
        class="absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2"
        style={{
          aspectRatio: ratio,
          width: `${fill ? 'max' : 'min'}(100cqw, calc(100cqh * ${ratio}))`,
        }}
      >
        <canvas ref={canvas} class="block h-full w-full" />
        {children}
      </div>
    </div>
  )
}

/** What vision sees. The label sits on the box so that nothing has to be matched by colour. */
export function Boxes({ boxes }: { boxes: Box[] }) {
  return (
    <>
      {boxes.map((box) => (
        <div
          key={`${box.label}${box.x}${box.y}`}
          class="absolute border-2 border-amber shadow-[0_0_0_1px_rgb(0_0_0/.5)]"
          style={{
            left: `${box.x * 100}%`,
            top: `${box.y * 100}%`,
            width: `${box.w * 100}%`,
            height: `${box.h * 100}%`,
          }}
        >
          <span
            class={cx(
              'absolute left-[-2px] whitespace-nowrap bg-amber px-1.5 font-semibold text-ink text-xs',
              box.y > 0.05 ? 'bottom-full' : 'top-0',
            )}
          >
            {box.label}
          </span>
        </div>
      ))}
    </>
  )
}

/** `children` go between the picture and what vision marks on it. */
export function Stage({ children }: { children?: ComponentChildren }) {
  const picture = slice('picture').value
  const boxes = slice('boxes').value
  return (
    <Video channel={MAIN} fill={picture.fill} class={cx(!picture.live && '[&_canvas]:opacity-35')}>
      {children}
      <Boxes boxes={boxes} />
    </Video>
  )
}
