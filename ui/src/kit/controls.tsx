import type { ComponentChildren, JSX } from 'preact'
import { useId, useState } from 'preact/hooks'
import { cx } from '../lib/format'
import { Icon, type IconName } from './Icon'

type ButtonProps = Omit<JSX.IntrinsicElements['button'], 'size' | 'icon'> & {
  /** `primary` is the one thing to do on the screen: at most one is visible. */
  kind?: 'primary' | 'plain' | 'quiet' | 'danger'
  icon?: IconName
  /** For a button with only an icon: its name. */
  label?: string
  pressed?: boolean
  busy?: boolean
}

const KINDS = {
  primary: 'bg-paper text-ink font-semibold hover:bg-paper-2 active:bg-paper-2',
  plain: 'edge bg-plate-2 font-medium hover:bg-plate-3 active:bg-plate-3',
  quiet: 'text-paper-2 font-medium hover:text-paper hover:bg-plate-2 active:bg-plate-3',
  danger: 'bg-red-solid text-paper font-semibold hover:brightness-110',
}

/**
 * Browsers only heed `autofocus` as a page loads and in dialogs. As a `ref`, this
 * gives the focus to what opens later, once what had it is gone.
 */
export const takeFocus = (el: HTMLElement | null) => {
  const had = document.activeElement
  if (had === document.body || !had?.getClientRects().length) el?.focus({ preventScroll: true })
}

export function Button({
  kind = 'plain',
  icon,
  label,
  pressed,
  busy,
  class: cls,
  children,
  ...rest
}: ButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={pressed}
      ref={rest.autofocus ? takeFocus : undefined}
      {...rest}
      disabled={rest.disabled || busy}
      class={cx(
        'cut cut-8 inline-flex h-11 shrink-0 items-center justify-center gap-2.5 whitespace-nowrap px-4.5 transition-colors tight:px-3.5',
        'disabled:pointer-events-none disabled:text-paper-3 disabled:bg-plate-2',
        KINDS[kind],
        pressed && 'bg-plate-3! text-paper',
        !children && 'w-11 px-0',
        cls as string,
      )}
    >
      {busy ? <Icon name="loader-circle" class="animate-spin" /> : icon && <Icon name={icon} />}
      {children}
    </button>
  )
}

export function Switch({
  on,
  label,
  disabled,
  onChange,
}: {
  on: boolean
  label: string
  disabled?: boolean
  onChange: (on: boolean) => void
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!on)}
      class="group flex h-11 w-14 shrink-0 items-center justify-center disabled:opacity-40"
    >
      <span
        class={cx(
          'cut cut-6 h-7 w-13 transition-colors',
          on ? 'bg-paper' : 'edge bg-plate-3 group-hover:bg-line-2',
        )}
      >
        <span
          class={cx(
            'cut absolute top-1 left-1 flex h-5 w-5 items-center justify-center [--cut:4px] transition-transform duration-140',
            on ? 'translate-x-6 bg-ink text-paper' : 'bg-paper-3',
          )}
        >
          {on && <Icon name="check" size={14} />}
        </span>
      </span>
    </button>
  )
}

export interface Option<T extends string> {
  value: T
  label: string
  icon?: IconName
  disabled?: boolean
  hint?: string
}

/** One of several things with a picture or a description. The look is up to each one. */
export function Choices<T extends string>({
  value,
  options,
  label,
  disabled,
  onChange,
  class: cls,
  each,
  children,
}: {
  value: T
  options: T[]
  label: string
  disabled?: boolean
  onChange: (value: T) => void
  class?: string
  each: (option: T, here: boolean) => string
  children: (option: T, here: boolean) => ComponentChildren
}) {
  const name = useId()
  return (
    <fieldset class={cls} disabled={disabled}>
      <legend class="sr-only">{label}</legend>
      {options.map((option) => (
        <label
          key={option}
          class={cx(
            'relative has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-flare',
            each(option, option === value),
          )}
        >
          <input
            type="radio"
            name={name}
            class="sr-only"
            checked={option === value}
            onChange={() => onChange(option)}
          />
          {children(option, option === value)}
        </label>
      ))}
    </fieldset>
  )
}

/** One of a few. With arrows it behaves like any radio group. */
export function Segmented<T extends string>({
  value,
  options,
  label,
  onChange,
  class: cls,
}: {
  value: T
  options: Option<T>[]
  label: string
  onChange: (value: T) => void
  class?: string
}) {
  const name = useId()
  return (
    <fieldset
      class={cx(
        'cut cut-8 edge inline-grid h-11 auto-cols-fr grid-flow-col bg-plate-2 tight:auto-cols-auto',
        cls,
      )}
    >
      <legend class="sr-only">{label}</legend>
      {options.map((option) => (
        <label
          key={option.value}
          title={option.hint}
          class={cx(
            'relative flex min-w-0 items-center justify-center gap-2 whitespace-nowrap px-4 font-medium transition-colors tight:px-2.5',
            'has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-flare',
            option.disabled
              ? 'text-paper-3/60'
              : value === option.value
                ? 'bg-plate-3 text-paper shadow-[inset_0_-2px_var(--color-paper)]'
                : 'text-paper-2 hover:text-paper',
          )}
        >
          <input
            type="radio"
            name={name}
            class="sr-only"
            checked={value === option.value}
            disabled={option.disabled}
            onChange={() => onChange(option.value)}
          />
          {option.icon && <Icon name={option.icon} size={18} />}
          <span class="truncate">{option.label}</span>
        </label>
      ))}
    </fieldset>
  )
}

export function Select<T extends string>({
  value,
  options,
  label,
  onChange,
  disabled,
  class: cls,
}: {
  value: T
  options: Option<T>[]
  label: string
  onChange: (value: T) => void
  disabled?: boolean
  class?: string
}) {
  return (
    <span class={cx('cut cut-8 edge inline-flex h-11 min-w-0 bg-plate-2 hover:bg-plate-3', cls)}>
      <select
        aria-label={label}
        disabled={disabled}
        value={value}
        onChange={(event) => onChange(event.currentTarget.value as T)}
        class="w-full appearance-none truncate bg-transparent pr-10 pl-4 font-medium disabled:text-paper-3"
      >
        {options.map((option) => (
          <option key={option.value} value={option.value} disabled={option.disabled} class="bg-plate-2">
            {option.label}
          </option>
        ))}
      </select>
      <Icon
        name="chevron-down"
        size={18}
        class="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-paper-3"
      />
    </span>
  )
}

/** A ruler. The value only leaves on release, so that dragging never sends half-way orders. */
export function Slider({
  value,
  min,
  max,
  step = 1,
  label,
  format = String,
  disabled,
  onChange,
}: {
  value: number
  min: number
  max: number
  step?: number
  label: string
  format?: (value: number) => string
  disabled?: boolean
  onChange: (value: number) => void
}) {
  const [draft, setDraft] = useState<number | null>(null)
  const shown = draft ?? value
  return (
    <span class="flex min-w-0 items-center gap-4">
      <input
        type="range"
        class="range"
        style={{ '--fill': `${((shown - min) / (max - min)) * 100}%` }}
        aria-label={label}
        aria-valuetext={format(shown)}
        min={min}
        max={max}
        step={step}
        value={shown}
        disabled={disabled}
        onInput={(event) => setDraft(event.currentTarget.valueAsNumber)}
        onChange={(event) => {
          setDraft(null)
          onChange(event.currentTarget.valueAsNumber)
        }}
      />
      <output class="w-20 shrink-0 text-right font-medium tabular-nums">{format(shown)}</output>
    </span>
  )
}

/** Text field. `onCommit` hears the value on Enter or when it loses focus; `onInput`, every letter. */
export function Field({
  label,
  hint,
  error,
  end,
  secret,
  onInput,
  onCommit,
  class: cls,
  ...rest
}: {
  label: string
  value?: string
  placeholder?: string
  hint?: string
  error?: string | null
  /** Shown as dots. */
  secret?: boolean
  disabled?: boolean
  maxLength?: number
  inputMode?: 'text' | 'decimal' | 'numeric' | 'url'
  end?: ComponentChildren
  onInput?: (value: string) => void
  onCommit?: (value: string) => void
  class?: string
}) {
  const id = useId()
  return (
    <div class={cx('grid gap-1.5', cls)}>
      <label for={id} class="text-paper-2 text-sm">
        {label}
      </label>
      <span
        class="cut cut-8 edge flex h-11 bg-plate-2 focus-within:bg-plate-3"
        style={error ? { '--edge': 'var(--color-red)' } : undefined}
      >
        <input
          {...rest}
          id={id}
          type={(secret ? 'password' : 'text') as 'text'}
          autocomplete="off"
          spellcheck={false}
          aria-invalid={!!error}
          aria-describedby={error || hint ? `${id}-hint` : undefined}
          class="w-full min-w-0 bg-transparent px-4 disabled:text-paper-3"
          onInput={(event) => onInput?.(event.currentTarget.value)}
          onChange={(event) => onCommit?.(event.currentTarget.value)}
          onKeyDown={(event) => event.key === 'Enter' && event.currentTarget.blur()}
        />
        {end}
      </span>
      {(error || hint) && (
        <span id={`${id}-hint`} class={cx('text-sm', error ? 'text-red' : 'text-paper-3')}>
          {error || hint}
        </span>
      )}
    </div>
  )
}
