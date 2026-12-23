import type { ComponentChildren } from 'preact'
import type { Tone } from '../bridge/types'
import { cx } from '../lib/format'
import { Icon, type IconName } from './Icon'
import { Leave } from './Leave'

export const TEXT: Record<Tone, string> = {
  ok: 'text-mint',
  info: 'text-ice',
  warn: 'text-amber',
  danger: 'text-red',
  idle: 'text-paper-2',
}
export const FILL: Record<Tone, string> = {
  ok: 'bg-mint',
  info: 'bg-ice',
  warn: 'bg-amber',
  danger: 'bg-red',
  idle: 'bg-paper-3',
}

/** A menu page: title, its own tools, and one scrolling body. */
export function Page({
  title,
  tools,
  tabs,
  children,
  bleed,
}: {
  title: string
  tools?: ComponentChildren
  tabs?: ComponentChildren
  children: ComponentChildren
  /** The body reaches the edges and does its own scrolling. */
  bleed?: boolean
}) {
  return (
    <main class="flex min-w-0 flex-1 flex-col">
      <header class="flex min-h-22 shrink-0 items-center gap-3 px-8 compact:min-h-16 compact:px-5">
        {/* At 200 % the tools need the width, and the sidebar already names the page. */}
        <h1
          class={cx('display mr-auto truncate text-d3 compact:text-d2', bleed && !!tools && 'tight:sr-only')}
        >
          {title}
        </h1>
        {tools}
        <Leave />
      </header>
      {tabs}
      <div
        class={cx(
          'relative min-h-0 flex-1',
          !bleed && 'overflow-y-auto px-8 pb-10 compact:px-5 compact:pb-6',
        )}
      >
        {children}
      </div>
    </main>
  )
}

/** The tab in use may be past the edge of a small window. */
const show = (tab: HTMLElement | null) => tab?.scrollIntoView({ block: 'nearest', inline: 'center' })

export function Tabs<T extends string>({
  value,
  tabs,
  label,
  onChange,
}: {
  value: T
  tabs: { value: T; label: string; count?: number }[]
  label: string
  onChange: (value: T) => void
}) {
  return (
    <nav
      aria-label={label}
      class="no-scrollbar flex h-11 shrink-0 gap-7 overflow-x-auto border-line border-b px-8 compact:gap-5 compact:px-5"
    >
      {tabs.map((tab) => (
        <button
          key={tab.value}
          type="button"
          ref={tab.value === value ? show : undefined}
          aria-current={tab.value === value ? 'page' : undefined}
          onClick={() => onChange(tab.value)}
          class={cx(
            '-mb-px flex shrink-0 items-center gap-2 border-b-2 font-medium transition-colors',
            tab.value === value
              ? 'border-flare text-paper'
              : 'border-transparent text-paper-2 hover:text-paper',
          )}
        >
          {tab.label}
          {!!tab.count && <span class="text-paper-3 tabular-nums">{tab.count}</span>}
        </button>
      ))}
    </nav>
  )
}

/** A block of rows under one heading. */
export function Section({
  title,
  note,
  tools,
  children,
  class: cls,
}: {
  title?: string
  note?: ComponentChildren
  tools?: ComponentChildren
  children: ComponentChildren
  class?: string
}) {
  return (
    <section class={cx('pt-8 first:pt-6 compact:pt-6 compact:first:pt-4', cls)}>
      {title && (
        <header class="flex min-h-11 items-center gap-3 border-line border-b pb-2">
          <h2 class="mr-auto font-semibold text-md">{title}</h2>
          {tools}
        </header>
      )}
      {note && <p class="max-w-prose pt-3 text-paper-2">{note}</p>}
      {children}
    </section>
  )
}

/** One setting: what it is on the left, its control on the right. */
export function Row({
  id,
  title,
  detail,
  tone,
  children,
  wide,
}: {
  /** Where the search of Settings lands. */
  id?: string
  title: ComponentChildren
  detail?: ComponentChildren
  tone?: Tone
  children?: ComponentChildren
  /** The control takes half of the row: sliders, long lists. */
  wide?: boolean
}) {
  return (
    <div
      id={id}
      class="flex min-h-16 items-center gap-6 border-line border-b py-2.5 compact:min-h-14 compact:gap-4"
    >
      <div class="min-w-0 flex-1">
        <div class="font-medium">{title}</div>
        {detail && <div class={cx('max-w-prose text-sm', tone ? TEXT[tone] : 'text-paper-2')}>{detail}</div>}
      </div>
      <div class={cx('flex shrink-0 items-center gap-2', wide && 'w-1/2 max-w-100 *:flex-1')}>{children}</div>
    </div>
  )
}

/** A quiet message inside a page. */
export function Note({
  tone = 'info',
  title,
  children,
  action,
}: {
  tone?: Tone
  title: string
  children?: ComponentChildren
  action?: ComponentChildren
}) {
  const icons: Record<Tone, IconName> = {
    ok: 'circle-check',
    info: 'info',
    warn: 'triangle-alert',
    danger: 'octagon-alert',
    idle: 'info',
  }
  return (
    <div
      role={tone === 'danger' ? 'alert' : 'status'}
      class="cut cut-8 flex items-center gap-4 bg-plate-2 py-3 pr-3 pl-5"
    >
      <Icon name={icons[tone]} class={TEXT[tone]} />
      <div class="min-w-0 flex-1">
        <div class="font-medium">{title}</div>
        {children && <div class="max-w-prose text-paper-2 text-sm">{children}</div>}
      </div>
      {action}
    </div>
  )
}

/** Nothing here yet, and what to do about it. */
export function Empty({
  icon,
  title,
  children,
  action,
}: {
  icon: IconName
  title: string
  children?: ComponentChildren
  action?: ComponentChildren
}) {
  return (
    <div class="flex min-h-80 flex-col items-start justify-center gap-3 py-12">
      <Icon name={icon} size={32} class="text-paper-3" />
      <h2 class="display text-d2">{title}</h2>
      {children && <p class="max-w-prose text-paper-2">{children}</p>}
      {action && <div class="flex gap-2 pt-3">{action}</div>}
    </div>
  )
}

/** Label and figure, for tables of facts. */
export function Fact({ label, children, tone }: { label: string; children: ComponentChildren; tone?: Tone }) {
  return (
    <div class="flex items-baseline justify-between gap-6 border-line border-b py-2.5">
      <dt class="text-paper-2">{label}</dt>
      <dd class={cx('text-right font-medium tabular-nums', tone && TEXT[tone])}>{children}</dd>
    </div>
  )
}
