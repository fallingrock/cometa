import { cx } from '../lib/format'
import type { Control, Move } from './types'

export interface Drawn {
  sticks: [number, number, number, number] | null
  triggers: [number, number]
  held: Control[]
  /** Controls the check has already seen. */
  seen?: (Control | Move)[]
  /** The control the assistant is asking for, and the stick axis (0…3). */
  ask?: Control | null
  askStick?: number | null
}

const BUTTONS: { id: Control; x: number; y: number; letter: string; r: number }[] = [
  { id: 'y', x: 296, y: 92, letter: 'Y', r: 12 },
  { id: 'x', x: 272, y: 116, letter: 'X', r: 12 },
  { id: 'b', x: 320, y: 116, letter: 'B', r: 12 },
  { id: 'a', x: 296, y: 140, letter: 'A', r: 12 },
  { id: 'back', x: 174, y: 108, letter: '', r: 8 },
  { id: 'start', x: 226, y: 108, letter: '', r: 8 },
]
/** The arrows of a stick the check wants to see: left, right, down, up. */
const WAYS = ['M-40 0l9-6v12z', 'M40 0l-9-6v12z', 'M0 40l-6-9h12z', 'M0 -40l-6 9h12z']
const ARROWS = [
  // Left x to the right, left y up, right x to the right, right y up.
  { at: [104, 116], d: 'M-6 0H34M24 -10L36 0L24 10' },
  { at: [104, 116], d: 'M0 6V-34M-10 -24L0 -36L10 -24' },
  { at: [254, 176], d: 'M-6 0H34M24 -10L36 0L24 10' },
  { at: [254, 176], d: 'M0 6V-34M-10 -24L0 -36L10 -24' },
]

/** A controller in line art, like the drones of Connection, moving with the one in the hands. */
export function Gamepad({
  sticks,
  triggers,
  held,
  seen,
  ask,
  askStick,
  class: cls,
}: Drawn & { class?: string }) {
  const tone = (id: Control) =>
    cx(
      ask === id
        ? 'fill-flare stroke-flare'
        : held.includes(id)
          ? 'fill-paper stroke-paper'
          : seen?.includes(id)
            ? 'fill-none stroke-mint'
            : seen
              ? 'fill-none stroke-paper-3'
              : 'fill-none stroke-current',
    )
  const stick = (x: number, y: number, i: 0 | 2, press: Control, name: 'l' | 'r') => (
    <g transform={`translate(${x} ${y})`}>
      <circle r="28" class="fill-none stroke-current" />
      {sticks && (
        <circle
          cx={sticks[i] * 10}
          cy={-(sticks[i + 1] ?? 0) * 10}
          r="18"
          class={cx(tone(press))}
          stroke-width="2"
        />
      )}
      {seen &&
        WAYS.map((d, way) => {
          const move = `${name}${way < 2 ? 'x' : 'y'}${way === 0 || way === 2 ? '-' : '+'}` as Move
          return <path key={move} d={d} class={seen.includes(move) ? 'fill-mint' : 'fill-line-2'} />
        })}
    </g>
  )
  const trigger = (x: number, i: 0 | 1, move: Move) => (
    <g>
      <rect
        x={x}
        y="8"
        width="44"
        height="16"
        class={cx('fill-none', seen?.includes(move) ? 'stroke-mint' : 'stroke-current')}
      />
      <rect x={x} y="8" width={44 * Math.max(0, Math.min(1, triggers[i]))} height="16" class="fill-paper" />
    </g>
  )
  return (
    <svg class={cls} viewBox="0 0 400 260" stroke-width="1.6" aria-hidden="true">
      {trigger(82, 0, 'lt')}
      {trigger(274, 1, 'rt')}
      <path d="M70 48L84 32H136L148 44V50H70Z" class={tone('lb')} />
      <path d="M330 48L316 32H264L252 44V50H330Z" class={tone('rb')} />
      <path
        d="M70 52H148C160 52 166 62 180 62H220C234 62 240 52 252 52H330C354 60 366 92 376 140C386 190 386 238 358 244C330 250 312 204 286 198C262 192 236 214 200 214C164 214 138 192 114 198C88 204 70 250 42 244C14 238 14 190 24 140C34 92 46 60 70 52Z"
        class="fill-none stroke-current"
      />
      {stick(104, 116, 0, 'ls', 'l')}
      {stick(254, 176, 2, 'rs', 'r')}
      <g transform="translate(146 176)">
        {(
          [
            ['up', 'M-8 -8V-24H8V-8L0 0Z'],
            ['down', 'M-8 8V24H8V8L0 0Z'],
            ['left', 'M-8 -8H-24V8H-8L0 0Z'],
            ['right', 'M8 -8H24V8H8L0 0Z'],
          ] as const
        ).map(([id, d]) => (
          <path key={id} d={d} class={tone(id)} />
        ))}
      </g>
      {BUTTONS.map((button) => (
        <g key={button.id}>
          <circle cx={button.x} cy={button.y} r={button.r} class={tone(button.id)} />
          {button.letter && (
            <text
              x={button.x}
              y={button.y + 5}
              text-anchor="middle"
              class={cx(
                'font-semibold text-sm',
                ask === button.id || held.includes(button.id) ? 'fill-ink' : 'fill-current',
              )}
            >
              {button.letter}
            </text>
          )}
        </g>
      ))}
      {askStick != null && ARROWS[askStick] && (
        <path
          transform={`translate(${ARROWS[askStick].at.join(' ')})`}
          d={ARROWS[askStick].d}
          class="fill-none stroke-flare"
          stroke-width="4"
        />
      )}
    </svg>
  )
}
