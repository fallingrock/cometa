import type { ComponentType } from 'preact'
import { useEffect, useRef, useState } from 'preact/hooks'
import { ask, slice, useSlice } from '../bridge/client'
import type { SettingsPage } from '../bridge/types'
import { Icon } from '../kit/Icon'
import { Page, Tabs } from '../kit/layout'
import { item } from '../kit/lists'
import { useLayer } from '../kit/overlay'
import { cx } from '../lib/format'
import { t } from '../lib/t'
import Flight from './Flight'
import { ENTRIES, PAGES, shown } from './find'
import Keys from './Keys'
import Links from './Links'
import Log from './Log'
import Pad from './Pad'
import Safety from './Safety'
import Simulator from './Simulator'
import Stream from './Stream'
import System from './System'
import { search } from './search'
import Video from './Video'
import Zones from './Zones'

const SCREENS: Record<SettingsPage, ComponentType> = {
  flight: Flight,
  pad: Pad,
  safety: Safety,
  zones: Zones,
  video: Video,
  practice: Simulator,
  links: Links,
  stream: Stream,
  system: System,
  keys: Keys,
  log: Log,
}

const go = (at: SettingsPage) => ask('page', { to: 'settings', at })

type Result = (typeof ENTRIES)[number]

function Results({ found, onPick }: { found: Result[]; onPick: (entry: Result) => void }) {
  if (!found.length)
    return (
      <p class="px-5 py-4 text-paper-2 text-sm">
        {t('Ningún ajuste se llama así. Prueba con otra palabra.')}
      </p>
    )
  return (
    <ul aria-label={t('Resultados')}>
      {found.map((entry) => (
        <li key={`${entry.page}.${entry.id}`}>
          <button type="button" class={cx(item(false), 'min-h-14 py-2')} onClick={() => onPick(entry)}>
            <span class="min-w-0">
              <span class="block font-medium">{t(entry.title)}</span>
              <span class="block text-paper-3 text-sm">
                {t(PAGES.find((page) => page.id === entry.page)?.title ?? '')}
              </span>
            </span>
          </button>
        </li>
      ))}
    </ul>
  )
}

/** Brings a row into sight, puts the focus on it and marks it for a moment. */
function land(row: HTMLElement) {
  for (let up = row.closest('details'); up; up = up.parentElement?.closest('details') ?? null) up.open = true
  row.scrollIntoView({ block: 'center' })
  row.querySelector<HTMLElement>('button, input, select')?.focus({ preventScroll: true })
  row.animate(
    [
      { backgroundColor: 'var(--color-plate-3)', boxShadow: 'inset 3px 0 0 var(--color-flare)' },
      { backgroundColor: 'var(--color-plate-3)', boxShadow: 'inset 3px 0 0 var(--color-flare)', offset: 0.7 },
      { backgroundColor: 'transparent', boxShadow: 'inset 3px 0 0 transparent' },
    ],
    { duration: 2200 },
  )
}

export default function Settings() {
  const at = slice('view').value.at ?? 'flight'
  const errors = useSlice('log')?.errors ?? 0
  const [query, setQuery] = useState('')
  const [wanted, setWanted] = useState<Result | null>(null)
  const body = useRef<HTMLDivElement>(null)
  const { source } = slice('flight').value
  const ownRates = useSlice('flight_setup')?.own_rates ?? false
  const found = search(
    ENTRIES.filter((entry) => shown(entry.id, source, ownRates)),
    query,
    t,
  )
  const searching = !!query.trim()
  useLayer(searching ? () => setQuery('') : undefined)

  // biome-ignore lint/correctness/useExhaustiveDependencies: a new page starts at its top
  useEffect(() => {
    body.current?.scrollTo(0, 0)
  }, [at])

  // The row may still be on its way: its page draws when the first state arrives.
  useEffect(() => {
    if (!wanted || wanted.page !== at) return
    let tries = 60
    let frame = 0
    const look = () => {
      const row = body.current?.querySelector<HTMLElement>(`#${wanted.id}`)
      if (row) land(row)
      if (row || !tries--) setWanted(null)
      else frame = requestAnimationFrame(look)
    }
    frame = requestAnimationFrame(look)
    return () => cancelAnimationFrame(frame)
  }, [wanted, at])

  const pick = (entry: Result) => {
    setQuery('')
    setWanted(entry)
    go(entry.page)
  }
  const Screen = SCREENS[at]
  const title = (id: SettingsPage) => t(PAGES.find((page) => page.id === id)?.title ?? '')
  return (
    <Page
      title={t('Ajustes')}
      bleed
      tools={
        <label class="cut cut-8 edge flex h-11 w-80 min-w-0 items-center gap-3 bg-plate-2 px-4 focus-within:bg-plate-3 compact:w-64">
          <Icon name="search" size={18} class="shrink-0 text-paper-3" />
          <input
            type="search"
            class="w-full min-w-0 bg-transparent [&::-webkit-search-cancel-button]:hidden"
            aria-label={t('Buscar un ajuste')}
            placeholder={t('Buscar un ajuste')}
            value={query}
            autocomplete="off"
            spellcheck={false}
            onInput={(event) => setQuery(event.currentTarget.value)}
            onKeyDown={(event) => {
              const first = found[0]
              if (event.key === 'Enter' && first) {
                event.currentTarget.blur()
                pick(first)
              }
            }}
          />
        </label>
      }
      tabs={
        <div class="hidden compact:block">
          <Tabs
            label={t('Secciones de Ajustes')}
            value={at}
            tabs={PAGES.map((page) => ({ value: page.id, label: t(page.title) }))}
            onChange={go}
          />
        </div>
      }
    >
      <div class="flex h-full border-line border-t compact:border-t-0">
        <nav
          aria-label={t('Secciones de Ajustes')}
          class="w-58 shrink-0 overflow-y-auto border-line border-r compact:hidden"
        >
          {searching ? (
            <Results found={found} onPick={pick} />
          ) : (
            PAGES.map((page) => (
              <button
                key={page.id}
                type="button"
                aria-current={page.id === at ? 'page' : undefined}
                onClick={() => go(page.id)}
                class={cx(item(page.id === at), 'h-12 font-medium', page.id !== at && 'text-paper-2')}
              >
                <span class="mr-auto truncate">{t(page.title)}</span>
                {page.id === 'log' && errors > 0 && (
                  <span class="text-red text-sm tabular-nums" title={t('Errores')}>
                    ◆ {errors}
                  </span>
                )}
              </button>
            ))
          )}
        </nav>
        <div
          ref={body}
          // The list of keys has nothing to focus: the page itself takes the arrows.
          {...(at === 'keys' && { tabIndex: 0, role: 'region', 'aria-label': title(at) })}
          class="relative min-w-0 flex-1 overflow-y-auto px-8 compact:px-5"
        >
          {searching && (
            <div class="hidden pt-2 compact:block">
              <Results found={found} onPick={pick} />
            </div>
          )}
          <div
            key={at}
            class={cx(at === 'log' ? 'h-full pb-4' : 'pb-10 compact:pb-6', searching && 'compact:hidden')}
          >
            <h2 class="sr-only">{title(at)}</h2>
            <Screen />
          </div>
        </div>
      </div>
    </Page>
  )
}
