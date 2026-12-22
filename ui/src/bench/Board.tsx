import { useEffect, useRef, useState } from 'preact/hooks'
import DRONES from '../connect/drones.json'
import { cx } from '../lib/format'
import { t } from '../lib/t'
import { attitude, css } from './tilt'
import type { Bench, Move } from './types'

/** How far each movement goes, on the drawing: roll, pitch, turn. */
const MOVES: Record<Move, [number, number, number]> = {
  rollRight: [28, 0, 0],
  rollLeft: [-28, 0, 0],
  pitchUp: [0, 28, 0],
  pitchDown: [0, -28, 0],
  yawRight: [0, 0, 40],
  yawLeft: [0, 0, -40],
}

const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches

/** The board on a table, seen from behind and above, held the way the real one is. */
export function Board({
  at,
  move,
  passed,
  dim,
}: {
  at: Bench['attitude']
  move: Move | null
  /** Movements seen so far: one more lights the board green. */
  passed: number
  dim?: boolean
}) {
  const [seen, setSeen] = useState(false)
  const before = useRef(passed)
  useEffect(() => {
    const more = passed > before.current
    before.current = passed
    if (!more) return
    setSeen(true)
    const timer = setTimeout(() => setSeen(false), 900)
    return () => clearTimeout(timer)
  }, [passed])
  const { roll = 0, pitch = 0, turn = 0 } = at ?? {}
  return (
    <div
      role="img"
      aria-label={t('La placa, inclinada como está de verdad')}
      class="grid aspect-square h-full max-h-180 max-w-full place-items-center [perspective:1100px]"
    >
      <div class="relative aspect-square w-[74%] [transform-style:preserve-3d] [transform:rotateX(44deg)]">
        {/* What it covers on the table. */}
        <div
          class="absolute inset-[12%] rounded-[16%] bg-line"
          style={{ transform: `translateZ(-90px) rotateZ(${turn}deg)`, filter: 'blur(14px)' }}
        />
        {move && <Ghost move={move} turn={turn} />}
        <div
          class={cx(
            'absolute inset-0 transition-[transform,color] duration-100 [transform-style:preserve-3d]',
            seen ? 'text-mint' : dim ? 'text-paper-3' : 'text-paper',
          )}
          style={{ transform: css(attitude(roll, pitch, turn)) }}
        >
          <Drawing class="text-line-2 [transform:translateZ(-9px)]" />
          <Drawing />
          {/* The front, which the drawing alone does not tell. */}
          <span class="absolute -top-[2%] left-1/2 h-[6%] w-[9%] -translate-x-1/2 bg-current [clip-path:polygon(50%_0,100%_100%,0_100%)]" />
        </div>
      </div>
    </div>
  )
}

function Drawing({ class: cls }: { class?: string }) {
  return (
    <svg
      class={cx('absolute inset-0 h-full w-full', cls)}
      viewBox={DRONES.board.vb}
      fill="none"
      stroke="currentColor"
      stroke-width="1.8"
      aria-hidden="true"
      // biome-ignore lint/security/noDangerouslySetInnerHtml: our own drawings
      dangerouslySetInnerHTML={{ __html: DRONES.board.g }}
    />
  )
}

/** The movement that is asked for, shown by an outline that keeps making it. */
function Ghost({ move, turn }: { move: Move; turn: number }) {
  const element = useRef<HTMLDivElement>(null)
  // Where the board pointed when the step began: the outline does not run away from it.
  const from = useRef({ move, turn })
  if (from.current.move !== move) from.current = { move, turn }
  const [roll, pitch, yaw] = MOVES[move]
  const start = from.current.turn
  const rest = css(attitude(0, 0, start))
  const goal = css(attitude(roll, pitch, start + yaw))
  useEffect(() => {
    if (still()) return
    const loop = element.current?.animate(
      [{ transform: rest }, { transform: goal, offset: 0.6 }, { transform: goal }],
      { duration: 1800, iterations: Number.POSITIVE_INFINITY, easing: 'ease-in-out' },
    )
    return () => loop?.cancel()
  }, [rest, goal])
  return (
    <div
      ref={element}
      class="absolute inset-[9%] rounded-[12%] border-2 border-ice border-dashed"
      style={{ transform: goal }}
    />
  )
}
