import { signal } from '@preact/signals'
import type { Map as LibreMap } from 'maplibre-gl'
import type { ComponentChildren } from 'preact'
import { useEffect, useRef } from 'preact/hooks'
import { ask, useSlice } from '../bridge/client'
import { Button, Select } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { clamp, cx, figure } from '../lib/format'
import { t } from '../lib/t'
import { MapTools, MapView, useMap } from '../map/MapView'
import { Everyone } from '../map/Pin'
import { type Base, credits, type Look } from '../map/style'
import { goTo, type Mode, mode, type Start } from './mode'
import { curtainKey } from './plan/curtain'
import { baseName, bounds, sheetName, sheetOver } from './plan/sheets'
import type { Sheet } from './plan/types'

/** What one side shows: a kind of ground, or one saved sheet. */
interface Source {
  id: string
  name: string
  sheet?: Sheet
}

function useSides() {
  const has = useSlice('basemap')
  const compare = useSlice('compare')
  if (!has || !compare) return undefined
  const grounds = (['streets', 'aerial', 'topo', 'forest'] as Base[])
    .filter((base) => base === 'streets' || has[base])
    .map((base): Source => ({ id: base, name: baseName(base) }))
  const sheets = compare.sheets.map((sheet): Source => ({ id: sheet.id, name: sheetName(sheet), sheet }))
  const all = [...grounds, ...sheets]
  const chosen = (id: string | null) => all.find((source) => source.id === id)
  // The most telling pair first: a photo against the drawn maps.
  const preferred = ['aerial', 'topo', 'streets', ...sheets.map((s) => s.id)].flatMap(
    (id) => chosen(id) ?? [],
  )
  const a = chosen(compare.a) ?? preferred[0] ?? (grounds[0] as Source)
  const b = chosen(compare.b) ?? preferred.find((source) => source.id !== a.id) ?? a
  return { has, compare, all, a, b, alone: all.length < 2 }
}

const lookOf = (source: Source): Look => ({
  base: source.sheet ? 'streets' : (source.id as Base),
  relief: false,
})

/** Choosing a sheet that is not in view takes the camera to it. */
function choose(side: 'a' | 'b', source: Source) {
  ask('compare.set', { side, source: source.id })
  if (source.sheet) goTo({ bounds: bounds(source.sheet) })
}

/** The two maps of the comparison, to move them together. */
const maps: (LibreMap | null)[] = [null, null]
/** A move asked for by the other map, which must not answer back. */
let following = false

function Together({ side }: { side: 0 | 1 }) {
  const map = useMap()
  useEffect(() => {
    maps[side] = map
    const other = () => maps[1 - side]
    const copy = (from: LibreMap, to: LibreMap) => {
      following = true
      to.jumpTo({
        center: from.getCenter(),
        zoom: from.getZoom(),
        bearing: from.getBearing(),
        pitch: from.getPitch(),
      })
      following = false
    }
    const move = () => {
      const to = other()
      if (to && !following) copy(map, to)
    }
    // The one that opens second starts where the first already is.
    const first = other()
    if (side === 1 && first) copy(first, map)
    map.on('move', move)
    return () => {
      map.off('move', move)
      maps[side] = null
    }
  }, [map, side])
  return null
}

/** The curtain while it is being dragged, before Rust hears of it. */
const dragged = signal<number | null>(null)

function Curtain({ split }: { split: number }) {
  const at = dragged.value ?? split
  const handle = useRef<HTMLDivElement>(null)
  // What Rust says wins once it arrives.
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new split is the reason.
  useEffect(() => {
    dragged.value = null
  }, [split])
  useEffect(() => {
    const el = handle.current
    if (!el) return
    // The gamepad: the cross moves it, A centres it.
    const nav = (event: Event) => {
      const way = (event as CustomEvent<string>).detail
      const args = curtainKey({ left: 'ArrowLeft', right: 'ArrowRight', ok: 'Enter' }[way] ?? '', false)
      if (!args) return
      event.preventDefault()
      ask('compare.split', args)
    }
    el.addEventListener('nav', nav)
    return () => el.removeEventListener('nav', nav)
  }, [])
  const drop = () => {
    const to = dragged.value
    if (to === null) return
    if (Math.round(to) === split) dragged.value = null
    else ask('compare.split', { to: Math.round(to) })
  }
  return (
    <div class="pointer-events-none absolute inset-y-0 z-10" style={{ left: `${at}%` }}>
      <span class="absolute inset-y-0 -left-px w-0.5 bg-paper" />
      <div
        ref={handle}
        role="slider"
        tabIndex={0}
        aria-label={t('Cortina entre los dos mapas')}
        aria-valuemin={5}
        aria-valuemax={95}
        aria-valuenow={Math.round(at)}
        aria-valuetext={t('~ % a la izquierda', figure(at))}
        class="-translate-x-1/2 pointer-events-auto absolute inset-y-0 left-0 flex w-12 cursor-ew-resize touch-none items-end justify-center pb-28"
        onKeyDown={(event) => {
          const args = curtainKey(event.key, event.shiftKey)
          if (!args) return
          event.preventDefault()
          event.stopPropagation()
          ask('compare.split', args)
        }}
        onPointerDown={(event) => {
          event.currentTarget.setPointerCapture(event.pointerId)
          dragged.value = split
        }}
        onPointerMove={(event) => {
          if (!event.currentTarget.hasPointerCapture(event.pointerId)) return
          const frame = event.currentTarget.parentElement?.parentElement?.getBoundingClientRect()
          if (frame) dragged.value = clamp(((event.clientX - frame.left) / frame.width) * 100, 5, 95)
        }}
        onPointerUp={drop}
        onPointerCancel={drop}
      >
        <span class="cut cut-8 flex size-11 items-center justify-center bg-paper text-ink">
          <Icon name="columns-2" />
        </span>
      </div>
    </div>
  )
}

/** Which side is which, on the map itself. */
function Tag({ name, class: cls }: { name: string; class: string }) {
  return (
    <p
      class={`cut cut-8 pointer-events-none absolute top-3 z-10 max-w-2/5 truncate bg-night/85 px-3 py-2 font-semibold tight:max-w-[calc(50%-16px)] tight:px-2 tight:text-sm ${cls}`}
    >
      {name}
    </p>
  )
}

function Instead({ start, children }: { start: Start; children: ComponentChildren }) {
  const sides = useSides()
  useEffect(
    () => () => {
      dragged.value = null
    },
    [],
  )
  if (!sides) return null
  const { a, b, has, compare } = sides
  const split = dragged.value ?? compare.split
  const over = (source: Source) => (source.sheet ? sheetOver(source.sheet) : undefined)
  // What both sides draw, said once.
  const credit = new Set(
    [a, b].flatMap(({ id, sheet }) => credits(has, { base: sheet?.layer ?? (id as Base) }).split(' · ')),
  )
  return (
    <div class={cx('absolute inset-0 overflow-hidden', !sides.alone && '[--credit:none]')}>
      <div class="absolute inset-0">
        <MapView label={t('Lado izquierdo')} look={lookOf(a)} over={over(a)} start={start}>
          <Together side={0} />
          {children}
          {sides.alone && <MapTools />}
        </MapView>
      </div>
      {!sides.alone && (
        <>
          <div class="absolute inset-0" style={{ clipPath: `inset(0 0 0 ${split}%)` }}>
            <MapView label={t('Lado derecho')} look={lookOf(b)} over={over(b)} start={start}>
              <Together side={1} />
              <Everyone />
              <MapTools class="top-16 right-4" />
            </MapView>
          </div>
          <Tag name={a.name} class="left-3" />
          <Tag name={b.name} class="right-3" />
          <p class="pointer-events-none absolute right-0 bottom-0 z-10 max-w-3/4 text-balance bg-night/70 px-2 py-1 text-right text-paper-2 text-xs">
            {[...credit].join(' · ')}
          </p>
          <Curtain split={compare.split} />
        </>
      )}
    </div>
  )
}

function Panel() {
  const sides = useSides()
  if (!sides) return null
  const { a, b, all, alone } = sides
  const pick = (side: 'a' | 'b', value: Source, label: string) => (
    <div class="grid gap-1.5">
      <span class="text-paper-2 text-sm">{label}</span>
      <Select
        label={label}
        value={value.id}
        options={all.map((source) => ({ value: source.id, label: source.name }))}
        onChange={(id) => {
          const found = all.find((source) => source.id === id)
          if (found) choose(side, found)
        }}
      />
      {value.sheet && (
        <Button kind="quiet" icon="locate" class="justify-self-start" onClick={() => choose(side, value)}>
          {t('Ir a la hoja')}
        </Button>
      )}
    </div>
  )
  return (
    <div class="grid gap-5 pt-5">
      <p class="display text-d2">{t('Dos mapas del mismo sitio')}</p>
      <p class="text-paper-2">
        {alone
          ? t('Solo tienes el mapa. Descarga la foto aérea o el topográfico de una zona para compararlos.')
          : t('Arrastra la cortina para pasar de uno a otro.')}
      </p>
      {!alone && (
        <>
          {pick('a', a, t('A la izquierda'))}
          {pick('b', b, t('A la derecha'))}
          <p class="text-paper-3 text-sm">
            {t('Con la cortina elegida: flechas 1 %, con Mayús 10 %, Intro la centra')}
          </p>
        </>
      )}
      <Button
        kind={alone ? 'primary' : 'plain'}
        icon="download"
        class="justify-self-start"
        onClick={() => {
          mode.value = 'download'
        }}
      >
        {t('Descargar una zona')}
      </Button>
    </div>
  )
}

export default { Panel, Instead } satisfies Mode
