import type { ComponentChildren } from 'preact'
import { useState } from 'preact/hooks'
import { ask } from '../bridge/client'
import { Button, Switch } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Dialog } from '../kit/overlay'
import { t } from '../lib/t'
import type { Data, Review } from './types'

function Part({ title, detail, children }: { title: string; detail: string; children: ComponentChildren }) {
  return (
    <section class="grid gap-2 border-line border-b pb-4">
      <div>
        <h3 class="font-medium text-paper">{title}</h3>
        <p class="text-sm">{detail}</p>
      </div>
      <div class="flex flex-wrap items-center gap-2">{children}</div>
    </section>
  )
}

export function Export({
  data,
  review,
  onClose,
}: {
  data: Data
  review: Extract<Review, { state: 'ready' }>
  onClose: () => void
}) {
  const [readings, setReadings] = useState(true)
  const views = data.clips.flatMap((clip, i) =>
    [clip.clean && { i, hud: false }, clip.hud && { i, hud: true }].filter((v) => !!v),
  )
  const name = (i: number, hud: boolean) =>
    data.clips[i]?.clean && data.clips[i]?.hud
      ? `${t('Vídeo ~', i + 1)} · ${hud ? t('Con datos') : t('Limpia')}`
      : t('Vídeo ~', i + 1)
  return (
    <Dialog
      title={t('Llevarse el vuelo')}
      onClose={onClose}
      wide
      actions={<Button onClick={onClose}>{t('Cerrar')}</Button>}
    >
      <Part
        title={t('Informe PDF y recorrido GeoJSON')}
        detail={t('Con la fecha y las posiciones. Se guardan en la carpeta de vuelos')}
      >
        {review.report && (
          <>
            <Button icon="file-text" onClick={() => ask('review.open', { what: 'pdf' })}>
              {t('Abrir el PDF')}
            </Button>
            <Button icon="map" onClick={() => ask('review.open', { what: 'geojson' })}>
              {t('Abrir el GeoJSON')}
            </Button>
          </>
        )}
        <Button
          kind={review.report ? 'quiet' : 'primary'}
          busy={review.exporting}
          onClick={() => ask('review.export')}
        >
          {review.report ? t('Crear de nuevo') : t('Crear el informe')}
        </Button>
      </Part>
      <Part
        title={t('Resumen JSON')}
        detail={t('Sin posiciones, fecha ni nombres. Siempre en un archivo nuevo')}
      >
        <span class="mr-auto flex items-center gap-2">
          <Switch on={readings} label={t('Con las lecturas')} onChange={setReadings} />
          {t('Con las lecturas')}
        </span>
        <Button icon="save" busy={review.saving} onClick={() => ask('review.save_json', { readings })}>
          {t('Guardar como…')}
        </Button>
      </Part>
      {views.length > 0 && (
        <Part
          title={t('Subtítulos SRT')}
          detail={t('Altura, velocidad, batería y retraso sobre el vídeo. Sin posiciones')}
        >
          {views.map(({ i, hud }) => (
            <Button
              key={`${i}${hud}`}
              icon="save"
              disabled={review.saving}
              onClick={() => ask('review.save_srt', { clip: i, hud })}
            >
              {name(i, hud)}
            </Button>
          ))}
        </Part>
      )}
      <Part title={t('Los archivos')} detail={t('Los originales del vuelo, tal como están en este equipo')}>
        {data.clips.map((clip, i) => (
          <Button key={clip.from} icon="video" onClick={() => ask('review.open', { what: 'video', n: i })}>
            {t('Vídeo ~', i + 1)}
          </Button>
        ))}
        <Button icon="folder-open" onClick={() => ask('review.open', { what: 'folder' })}>
          {t('Abrir la carpeta')}
        </Button>
      </Part>
      {review.saved && (
        <p role="status" class="flex flex-wrap items-center gap-3">
          <Icon name="circle-check" class="text-mint" />
          <span class="mr-auto min-w-0 truncate text-paper">{t('Guardado: ~', review.saved)}</span>
          <Button kind="quiet" onClick={() => ask('review.open', { what: 'saved' })}>
            {t('Ver en su carpeta')}
          </Button>
        </p>
      )}
    </Dialog>
  )
}
