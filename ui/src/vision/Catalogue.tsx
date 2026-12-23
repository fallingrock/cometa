import { useEffect, useRef, useState } from 'preact/hooks'
import { ask, useSlice } from '../bridge/client'
import { Button, Select, takeFocus } from '../kit/controls'
import { Empty } from '../kit/layout'
import { item } from '../kit/lists'
import { useLayer } from '../kit/overlay'
import { bytes, cx } from '../lib/format'
import { msg, t } from '../lib/t'
import { ModelCard } from './Card'
import type { Item, Topic } from './types'

type Filter = 'all' | 'installed' | 'live' | 'photo' | Topic
const FILTERS: [Filter, string][] = [
  ['all', msg('Todos los modelos')],
  ['installed', msg('Instalados')],
  ['live', msg('Para el vídeo en directo')],
  ['photo', msg('Solo para fotos')],
  ['fauna', msg('Fauna')],
  ['people', msg('Personas')],
  ['fire', msg('Fuego y humo')],
  ['plants', msg('Vegetación')],
]

const keeps = (one: Item, filter: Filter) => {
  if (filter === 'all') return true
  if (filter === 'installed') return one.installed
  if (filter === 'live' || filter === 'photo') return one.video === (filter === 'live')
  return one.topics.includes(filter)
}

/** Where the list and the card do not fit side by side. Same as `compact` in app.css. */
const NARROW = '(max-width: 1119px), (max-height: 699px)'

function useNarrow(): boolean {
  const [narrow, setNarrow] = useState(() => matchMedia(NARROW).matches)
  useEffect(() => {
    const query = matchMedia(NARROW)
    const look = () => setNarrow(query.matches)
    query.addEventListener('change', look)
    return () => query.removeEventListener('change', look)
  }, [])
  return narrow
}

function status(one: Item): [string, string] {
  if (one.damaged) return [t('Dañado'), 'text-red']
  if (one.inUse) return [t('En uso'), 'text-mint']
  if (one.installed) return [t('Descargado'), 'text-paper-2']
  return [bytes(one.size), 'text-paper-3 tabular-nums']
}

export function Catalogue() {
  const models = useSlice('models')
  const [filter, setFilter] = useState<Filter>('all')
  const [opened, setOpened] = useState(false)
  const narrow = useNarrow()
  const card = narrow && opened
  useLayer(card ? () => setOpened(false) : undefined)
  // The list hides under the card: the focus comes back to the row that opened it.
  const row = useRef<HTMLButtonElement | null>(null)
  useEffect(() => {
    if (!card) takeFocus(row.current)
  }, [card])
  if (!models) return null
  const shown = models.items.filter((one) => keeps(one, filter))
  const open = (id: string) => {
    ask('models.show', { id })
    setOpened(true)
  }
  return (
    <div class="flex h-full">
      <nav
        aria-label={t('Modelos')}
        class={cx(
          'flex w-72 shrink-0 flex-col border-line border-r',
          narrow && (card ? 'hidden' : 'w-full border-r-0'),
        )}
      >
        <div class="shrink-0 border-line border-b p-3 compact:px-5">
          <Select
            class="w-full"
            label={t('Mostrar')}
            value={filter}
            options={FILTERS.map(([value, label]) => ({ value, label: t(label) }))}
            onChange={setFilter}
          />
        </div>
        <ul class={shown.length ? 'min-h-0 flex-1 overflow-y-auto' : 'hidden'}>
          {shown.map((one) => {
            const [words, tone] = status(one)
            const here = !narrow && one.id === models.card?.id
            return (
              <li key={one.id} class="flex">
                <button
                  type="button"
                  aria-current={here ? 'true' : undefined}
                  onClick={(event) => {
                    row.current = event.currentTarget
                    open(one.id)
                  }}
                  class={cx(item(here), 'min-h-16 py-2')}
                >
                  <span class="min-w-0 flex-1">
                    <span class="block font-medium">{one.title}</span>
                    <span class="block text-paper-3 text-sm">{one.name}</span>
                  </span>
                  <span class={cx('shrink-0 text-sm', tone)}>{words}</span>
                </button>
              </li>
            )
          })}
        </ul>
        {!shown.length && (
          <div class="min-h-0 flex-1 overflow-y-auto px-5">
            <Empty
              icon="box"
              title={t('Nada aquí todavía')}
              action={<Button onClick={() => setFilter('all')}>{t('Ver todos los modelos')}</Button>}
            >
              {t('Ningún modelo de este grupo está en este ordenador.')}
            </Empty>
          </div>
        )}
      </nav>
      {(!narrow || card) && models.card && (
        <ModelCard
          key={models.card.id}
          card={models.card}
          models={models}
          back={narrow ? () => setOpened(false) : undefined}
        />
      )}
    </div>
  )
}
