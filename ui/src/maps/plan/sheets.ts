import { day } from '../../lib/format'
import { t } from '../../lib/t'
import type { Base, Over } from '../../map/style'
import { far } from './read'
import type { Sheet } from './types'

export const baseName = (base: Base) =>
  ({
    streets: t('Mapa'),
    aerial: t('Foto aérea'),
    topo: t('Topográfico'),
    forest: t('Vegetación'),
  })[base]

/** «Foto aérea · 12 nov 2026 · 2,1 km» */
export function sheetName(sheet: Sheet): string {
  const [value, unit] = far(sheet.metres)
  return [baseName(sheet.layer), sheet.date ? day(sheet.date, 'short') : null, `${value} ${unit}`]
    .filter(Boolean)
    .join(' · ')
}

export const bounds = ({ corners }: Sheet): [[number, number], [number, number]] => [corners[3], corners[1]]

/** A saved picture laid on the ground, under the names of the places. */
export function sheetOver(sheet: Sheet, address = `sheet/${sheet.id}`): Over {
  return {
    sources: {
      sheet: {
        type: 'image',
        url: sheet.url ?? new URL(address, document.baseURI).href,
        coordinates: sheet.corners,
      },
    },
    ground: [{ id: 'sheet', type: 'raster', source: 'sheet', paint: { 'raster-fade-duration': 0 } }],
  }
}
