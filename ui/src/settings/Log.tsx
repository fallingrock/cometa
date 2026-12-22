import { useEffect, useRef, useState } from 'preact/hooks'
import { ask, call, useSlice } from '../bridge/client'
import { Button, Field, Segmented } from '../kit/controls'
import { Empty, TEXT } from '../kit/layout'
import { item, Rows } from '../kit/lists'
import { Dialog, Sure } from '../kit/overlay'
import { clock, cx } from '../lib/format'
import { msg, t } from '../lib/t'
import { fold } from './search'
import type { LogCounts, LogLine } from './types'

const TONE = { debug: 'idle', info: 'idle', warn: 'warn', error: 'danger' } as const
const LEVEL = { debug: msg('Detalle'), info: msg('Nota'), warn: msg('Aviso'), error: msg('Error') }
/** As many as the core keeps. */
const KEPT = 2000

/** The lines read so far. They outlive the page, so that coming back only asks for the new ones. */
let read: { cleared: number; lines: LogLine[] } = { cleared: -1, lines: [] }

/** Asks for what is new each time the counters move; `null` until the first answer. */
function useLines(counts: LogCounts | undefined, paused: boolean): LogLine[] | null {
  const [lines, setLines] = useState<LogLine[] | null>(read.cleared < 0 ? null : read.lines)
  const last = counts?.last
  const cleared = counts?.cleared
  useEffect(() => {
    if (paused || last == null || cleared == null) return
    let current = true
    if (read.cleared !== cleared) read = { cleared, lines: [] }
    call<{ lines: LogLine[] }>('log.lines', { after: read.lines.at(-1)?.seq ?? 0 }).then((found) => {
      // Another answer may have got here first with some of the same.
      const seen = read.lines.at(-1)?.seq ?? 0
      read = {
        cleared,
        lines: [...read.lines, ...found.lines.filter((line) => line.seq > seen)].slice(-KEPT),
      }
      if (current) setLines(read.lines)
    })
    return () => {
      current = false
    }
  }, [last, cleared, paused])
  return lines
}

type Filter = 'all' | 'warn' | 'error'

function Lines({ counts }: { counts: LogCounts | undefined }) {
  const [filter, setFilter] = useState<Filter>('all')
  const [query, setQuery] = useState('')
  const [paused, setPaused] = useState(false)
  const [chosen, setChosen] = useState<number | null>(null)
  const [clear, setClear] = useState(false)
  const lines = useLines(counts, paused)
  const words = fold(query)
  const shown = (lines ?? []).filter(
    (line) =>
      (filter === 'all' || line.level === 'error' || (filter === 'warn' && line.level === 'warn')) &&
      (!words || fold(line.text).includes(words)),
  )
  const open = shown.find((line) => line.seq === chosen)
  const list = useRef<HTMLDivElement>(null)
  // It follows the newest line until the pilot scrolls up to read.
  const follow = useRef(true)
  const newest = shown.at(-1)?.seq
  // biome-ignore lint/correctness/useExhaustiveDependencies: new or refiltered lines move the list
  useEffect(() => {
    const box = list.current?.firstElementChild as HTMLElement | undefined
    if (!box) return
    if (follow.current) box.scrollTop = box.scrollHeight
    const look = () => {
      follow.current = box.scrollTop + box.clientHeight >= box.scrollHeight - 40
    }
    box.addEventListener('scroll', look, { passive: true })
    return () => box.removeEventListener('scroll', look)
  }, [newest, filter, words])
  return (
    <>
      <div class="flex flex-wrap items-end gap-2 pb-3">
        <Segmented
          label={t('Qué se ve')}
          value={filter}
          options={[
            { value: 'all', label: t('Todo') },
            { value: 'warn', label: `${t('Avisos')} ${counts?.warnings ?? 0}` },
            { value: 'error', label: `${t('Errores')} ${counts?.errors ?? 0}` },
          ]}
          onChange={setFilter}
        />
        <Field class="min-w-40 flex-1" label={t('Buscar en el registro')} value={query} onInput={setQuery} />
        <Button
          icon={paused ? 'play' : 'pause'}
          label={paused ? t('Seguir leyendo') : t('Pausar')}
          pressed={paused}
          onClick={() => setPaused(!paused)}
        />
        <Button kind="quiet" icon="trash-2" label={t('Vaciar el registro')} onClick={() => setClear(true)} />
      </div>
      <div ref={list} class="flex min-h-40 flex-1 flex-col border-line border-t tight:h-72 tight:flex-none">
        {shown.length ? (
          <Rows items={shown} height={44} label={t('Registro')} class="min-h-0 flex-1">
            {(line) => (
              <button
                type="button"
                class={cx(item(line.seq === chosen), 'h-full gap-3! px-2!')}
                onClick={() => setChosen(line.seq === chosen ? null : line.seq)}
              >
                <span class="shrink-0 font-mono text-paper-3 text-sm tabular-nums">{line.stamp}</span>
                <span class={cx('w-16 shrink-0 text-sm', TEXT[TONE[line.level]])}>
                  {t(LEVEL[line.level])}
                </span>
                <span class="truncate font-mono text-sm">{line.text}</span>
              </button>
            )}
          </Rows>
        ) : (
          lines && (
            <Empty icon="list" title={lines.length ? t('Nada con ese filtro') : t('El registro está vacío')}>
              {lines.length
                ? t('Cambia el filtro o la búsqueda.')
                : t('Aquí aparece lo que hace Cometa mientras está abierto.')}
            </Empty>
          )
        )}
      </div>
      {open && (
        <p class="selectable max-h-32 shrink-0 overflow-y-auto break-all border-line border-t pt-2 font-mono text-sm">
          {open.text}
        </p>
      )}
      {clear && (
        <Sure
          title={t('¿Vaciar el registro?')}
          yes={t('Vaciar el registro')}
          onClose={() => setClear(false)}
          onYes={() => ask('log.clear')}
        >
          <p>
            {t('Se borra lo que ves aquí y el historial de control. El archivo del registro se conserva.')}
          </p>
        </Sure>
      )}
    </>
  )
}

type Event = { at: number; title: string; detail: string }

/** Who was flying and what was heard, as it happened. */
function History({ counts }: { counts: LogCounts | undefined }) {
  const [events, setEvents] = useState<Event[] | null>(null)
  // biome-ignore lint/correctness/useExhaustiveDependencies: the counters say when to ask again
  useEffect(() => {
    call<{ events: Event[] }>('log.history').then((found) => setEvents(found.events.reverse()))
  }, [counts?.last, counts?.cleared])
  if (!events) return null
  if (!events.length)
    return (
      <Empty icon="history" title={t('Sin eventos de control ni avisos')}>
        {t('Aquí queda cada cambio de quién manda y cada aviso que suena.')}
      </Empty>
    )
  return (
    <>
      <p class="pb-2 text-paper-2 text-sm">{t('El envío local no confirma la respuesta del dron.')}</p>
      <ul class="min-h-0 flex-1 overflow-y-auto border-line border-t">
        {events.map((event) => (
          <li key={`${event.at}·${event.title}·${event.detail}`} class="flex gap-4 border-line border-b py-2">
            <span class="w-14 shrink-0 text-paper-3 text-sm tabular-nums">{clock(event.at)}</span>
            <span class="min-w-0">
              <span class="block font-medium">{event.title}</span>
              <span class="block text-paper-2 text-sm">{event.detail}</span>
            </span>
          </li>
        ))}
      </ul>
    </>
  )
}

/** Exactly what the issue would carry, to be read before it is opened. */
function Send() {
  const [shown, setShown] = useState<{ text: string; file: string | null } | null>(null)
  useEffect(() => {
    call<{ text: string; file: string | null } | null>('log.preview').then(setShown)
  }, [])
  const cancel = () => ask('log.send.cancel')
  return (
    <Dialog
      title={t('Enviar diagnóstico')}
      wide
      onClose={cancel}
      actions={
        <>
          <Button autofocus onClick={cancel}>
            {t('Cancelar')}
          </Button>
          <Button kind="primary" icon="external-link" onClick={() => ask('log.send.confirm')}>
            {t('Abrir la incidencia')}
          </Button>
        </>
      }
    >
      <p>
        {t(
          'Revisa el diagnóstico redactado antes de abrir la incidencia en GitHub. Tú envías el formulario.',
        )}
      </p>
      {shown?.file && (
        <p class="text-amber">
          {t('El diagnóstico es largo: se ha guardado un archivo para adjuntarlo a la incidencia.')}{' '}
          {shown.file}
        </p>
      )}
      <pre class="selectable max-h-80 overflow-auto whitespace-pre-wrap break-all bg-night p-3 font-mono text-sm">
        {shown?.text}
      </pre>
    </Dialog>
  )
}

export default function Log() {
  const counts = useSlice('log')
  const [what, setWhat] = useState<'lines' | 'history'>('lines')
  return (
    <div class="flex h-full max-w-260 flex-col pt-6 compact:pt-4 tight:h-auto">
      <div class="flex flex-wrap items-center gap-2 pb-3">
        <Segmented
          class="mr-auto"
          label={t('Registro')}
          value={what}
          options={[
            { value: 'lines', label: t('Registro') },
            { value: 'history', label: t('Control y avisos') },
          ]}
          onChange={setWhat}
        />
        <Button kind="quiet" icon="copy" onClick={() => ask('log.copy')}>
          {t('Copiar')}
        </Button>
        <Button kind="quiet" icon="save" onClick={() => ask('log.save')}>
          {t('Guardar')}
        </Button>
        <Button icon="send" onClick={() => ask('log.send')}>
          {t('Enviar diagnóstico')}
        </Button>
      </div>
      {what === 'lines' ? <Lines counts={counts} /> : <History counts={counts} />}
      {counts?.sending && <Send />}
    </div>
  )
}
