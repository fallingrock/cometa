import { computed, signal } from '@preact/signals'
import { useEffect, useState } from 'preact/hooks'
import { ask, slice, useSlice } from '../bridge/client'
import { Button, Select, Switch } from '../kit/controls'
import { Row } from '../kit/layout'
import { Progress } from '../kit/lists'
import { Num } from '../kit/Num'
import { figure } from '../lib/format'
import { t } from '../lib/t'
import { goTo, type Mode, mode } from './mode'
import { bounds, sheetName, sheetOver } from './plan/sheets'

/** Whether the green layer covers the photo. */
const marked = signal(true)

const over = computed(() => {
  const found = slice('forest').value?.result?.sheet
  return found && marked.value ? sheetOver(found, `sheet/forest-${found.id}`) : undefined
})

function Panel() {
  const forest = useSlice('forest')
  const [picked, setPicked] = useState<string | null>(null)
  const result = forest?.result
  const sheets = forest?.sheets ?? []
  const sheet = sheets.find((s) => s.id === picked) ?? sheets.at(-1)
  const found = result?.sheet.id
  // biome-ignore lint/correctness/useExhaustiveDependencies: once per new result.
  useEffect(() => {
    if (!result) return
    marked.value = true
    goTo({ bounds: bounds(result.sheet) })
  }, [found])
  if (!forest) return null
  if (forest.read && !sheets.length)
    return (
      <div class="grid grid-cols-1 gap-5 pt-5">
        <p class="display text-d2">{t('Cuánto verde hay en una zona')}</p>
        <p class="text-paper-2">
          {t('Se calcula sobre una foto aérea guardada en este equipo. Descarga primero la de tu zona.')}
        </p>
        <Button
          kind="primary"
          icon="download"
          class="justify-self-start"
          onClick={() => {
            mode.value = 'download'
          }}
        >
          {t('Descargar una foto aérea')}
        </Button>
      </div>
    )
  const hectares = (metres: number) => `${figure(metres / 10_000, metres < 100_000 ? 1 : 0)} ha`
  return (
    <div class="grid grid-cols-1 gap-5 pt-5">
      <p class="display text-d2">{t('Cuánto verde hay en una zona')}</p>
      <div class="grid gap-1.5">
        <span class="text-paper-2 text-sm">{t('Foto aérea')}</span>
        <Select
          label={t('Foto aérea')}
          value={sheet?.id ?? ''}
          disabled={forest.busy || !sheet}
          options={sheets.map((s) => ({ value: s.id, label: sheetName(s) }))}
          onChange={(id) => {
            setPicked(id)
            const next = sheets.find((s) => s.id === id)
            if (next) goTo({ bounds: bounds(next) })
          }}
        />
      </div>
      {forest.busy ? (
        <Progress label={t('Analizando la foto…')} value={null} />
      ) : (
        <Button
          kind={result && result.sheet.id === sheet?.id ? 'plain' : 'primary'}
          icon="scan"
          disabled={!sheet}
          onClick={() => sheet && ask('forest.analyze', { sheet: sheet.id })}
        >
          {t('Analizar la foto')}
        </Button>
      )}
      {result && (
        <div class="grid">
          <p class="flex items-baseline gap-2">
            <Num value={figure(result.fraction * 100)} class="text-d4" />
            <span class="display text-d2">%</span>
          </p>
          <p class="text-paper-2">{t('de la foto se ve verde: unas ~', hectares(result.area))}</p>
        </div>
      )}
      <p class="text-paper-3 text-sm">
        {t(
          'Es una estimación por color, no un inventario: no distingue árboles de matorral ni de hierba, y la sombra o el agua pueden confundirla.',
        )}
      </p>
      {result && (
        <div class="grid">
          <Row title={t('Marcar lo verde')}>
            <Switch
              label={t('Marcar lo verde')}
              on={marked.value}
              onChange={(on) => {
                marked.value = on
              }}
            />
          </Row>
          <div class="flex flex-wrap gap-2 pt-3">
            <Button icon="external-link" onClick={() => ask('forest.open')}>
              {t('Abrir la imagen')}
            </Button>
            <Button kind="quiet" icon="x" onClick={() => ask('forest.clear')}>
              {t('Quitar')}
            </Button>
          </div>
        </div>
      )}
    </div>
  )
}

export default { Panel, over } satisfies Mode
