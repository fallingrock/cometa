import { cx } from '../lib/format'

const NARROW = ',.°: '
const SIGN = '+−'

/** Figures in Big Shoulders, each in its own cell so that the number never dances. */
export function Num({ value, class: cls }: { value: string; class?: string }) {
  return (
    <span class={cx('num', cls)}>
      <span class="sr-only">{value}</span>
      {[...value].map((char, i) => (
        <i
          // biome-ignore lint/suspicious/noArrayIndexKey: the position is the identity of a digit
          key={i}
          aria-hidden="true"
          class={
            NARROW.includes(char) ? 'p' : SIGN.includes(char) ? 's' : /\d|—/.test(char) ? undefined : 'w'
          }
        >
          {char}
        </i>
      ))}
    </span>
  )
}
