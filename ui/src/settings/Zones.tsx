import { useState } from 'preact/hooks'
import { ask, call, slice, useSlice } from '../bridge/client'
import { Button, Field, Switch } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Note, Row, Section, TEXT } from '../kit/layout'
import { cx, day } from '../lib/format'
import { lang, msg, t } from '../lib/t'
import type { Airspace } from '../maps/types'
import { Toggle } from './Setting'
import type { Find } from './types'

export const FIND: Find[] = [
  {
    id: 'zones_data',
    title: msg('Zonas de vuelo de ENAIRE'),
    words: msg('espacio aéreo, actualizar, restricciones'),
  },
  { id: 'enaire_show', title: msg('Mostrar las zonas en el mapa'), words: msg('espacio aéreo') },
  { id: 'enaire_aero', title: msg('Zonas aeronáuticas') },
  { id: 'enaire_urbano', title: msg('Zonas urbanas') },
  { id: 'enaire_infra', title: msg('Zonas de infraestructuras') },
  { id: 'pilot', title: msg('Tu posición'), words: msg('ubicación, GPS, GNSS') },
  { id: 'weather_enabled', title: msg('Consultar el tiempo'), words: msg('meteorología, viento') },
  { id: 'traffic_enabled', title: msg('Mostrar otros aviones'), words: msg('tráfico, ADS-B') },
]

const date = (stamp: string | null) => (stamp ? day(Date.parse(stamp) / 1000) : '—')

function Official({ zones }: { zones: Airspace['zones'] }) {
  const shown = useSlice('settings')?.values.enaire_show
  const data = zones.data
  return (
    <Section
      title={t('Zonas de vuelo de ENAIRE')}
      note={t('Aviso orientativo. No es el visor oficial de ENAIRE ni una autorización de vuelo.')}
    >
      {zones.error && (
        <div class="pt-3">
          <Note tone="warn" title={zones.error}>
            {data && t('Se siguen usando las zonas que ya había.')}
          </Note>
        </div>
      )}
      <Row
        id="zones_data"
        title={
          zones.loading
            ? t('Leyendo las zonas…')
            : data
              ? t('Descargadas el ~', date(data.downloaded))
              : t('Aún no hay zonas descargadas')
        }
        tone={data?.old ? 'warn' : undefined}
        detail={
          data && (
            <>
              {data.old && data.days != null && (
                <span class="block">{t('Tienen ~ días: conviene actualizarlas', data.days)}</span>
              )}
              <span class="block text-paper-2">
                {t(
                  '~ aeronáuticas, ~ urbanas, ~ de infraestructuras',
                  ...data.counts.map((n) => n.toLocaleString(lang.value)),
                )}
              </span>
              {!!data.discarded && (
                <span class="block text-paper-2">{t('~ zonas no se han podido leer', data.discarded)}</span>
              )}
            </>
          )
        }
      >
        <Button
          kind={!zones.loading && (!data || data.old) ? 'primary' : 'plain'}
          icon="download"
          busy={zones.updating}
          disabled={zones.loading}
          onClick={() => ask('airspace.update')}
        >
          {data ? t('Actualizar') : t('Descargar las zonas')}
        </Button>
      </Row>
      <Toggle of="enaire_show" title={t('Mostrar las zonas en el mapa')} />
      <Toggle
        of="enaire_aero"
        title={t('Zonas aeronáuticas')}
        detail={t('Aeropuertos, helipuertos y espacio controlado')}
        disabled={!shown}
      />
      <Toggle
        of="enaire_urbano"
        title={t('Zonas urbanas')}
        detail={t('Ciudades y pueblos')}
        disabled={!shown}
      />
      <Toggle
        of="enaire_infra"
        title={t('Zonas de infraestructuras')}
        detail={t('Instalaciones protegidas')}
        disabled={!shown}
      />
      <Row title={t('Visor oficial')} detail={t('ENAIRE Drones, en el navegador')}>
        <Button icon="external-link" onClick={() => ask('airspace.site')}>
          {t('Abrir')}
        </Button>
      </Row>
    </Section>
  )
}

function You({ pilot }: { pilot: Airspace['pilot'] }) {
  const windows = slice('view').value.os === 'windows'
  const set = (key: 'windows' | 'ip', on: boolean) => ask('pilot.set', { key, on })
  return (
    <Section
      title={t('Tu posición')}
      note={t('Para el mapa, el tiempo y saber a qué distancia tienes el dron.')}
    >
      <Row id="pilot" title={pilot.fix ?? t('Sin posición')} detail={pilot.fix ? undefined : pilot.status} />
      {windows && (
        <Row
          title={t('Ubicación de Windows')}
          detail={t('La que da el sistema, de unos metros a cientos. No la envía Cometa.')}
        >
          <Switch
            label={t('Ubicación de Windows')}
            on={pilot.windows}
            onChange={(on) => set('windows', on)}
          />
        </Row>
      )}
      <Row
        title={t('Por la conexión a internet')}
        detail={t(
          'Aproximada, de varios kilómetros. Tu dirección IP se envía a ipwho.is o ipapi.co. No sirve para mirar las zonas.',
        )}
      >
        <Switch label={t('Por la conexión a internet')} on={pilot.ip} onChange={(on) => set('ip', on)} />
      </Row>
      <Row
        title={t('Receptor GNSS por USB')}
        detail={
          <>
            {pilot.port
              ? t('Conectado en ~', pilot.port)
              : t('De unos metros: u-blox, Septentrio o NovAtel. No se envía nada.')}
            {!pilot.canSearch && (
              <span class="block text-amber">{t('Desconecta el dron para buscar el receptor')}</span>
            )}
          </>
        }
      >
        {pilot.port && (
          <Button kind="quiet" onClick={() => ask('pilot.auto')}>
            {t('Olvidar')}
          </Button>
        )}
        <Button
          icon="search"
          busy={pilot.searching}
          disabled={!pilot.canSearch}
          onClick={() => ask('pilot.find')}
        >
          {t('Buscar')}
        </Button>
      </Row>
    </Section>
  )
}

function Weather({ weather }: { weather: Airspace['weather'] }) {
  const on = useSlice('settings')?.values.weather_enabled
  const { wind } = weather
  return (
    <Section title={t('El tiempo')}>
      <Toggle
        of="weather_enabled"
        title={t('Consultar el tiempo')}
        detail={t('Viento y visibilidad de Open-Meteo. Se envía tu posición redondeada, a 1 km.')}
      />
      {(on || weather.demo) && (
        <Row
          title={
            wind ? (
              <span class={cx(wind.tone !== 'ok' && TEXT[wind.tone])}>{t('Viento: ~', wind.text)}</span>
            ) : (
              t('Sin datos del viento')
            )
          }
          detail={
            weather.demo
              ? t('Viento del simulador, sin red')
              : (weather.error ??
                (weather.located ? weather.place : t('Falta una posición: elige cómo obtenerla arriba')))
          }
        >
          {!weather.demo && (
            <Button icon="refresh-cw" busy={weather.loading} onClick={() => ask('weather.refresh')}>
              {t('Actualizar')}
            </Button>
          )}
        </Row>
      )}
      {weather.neo && (
        <Toggle
          of="weather_block_takeoff"
          title={t('No despegar con demasiado viento')}
          detail={t('Solo con el DJI Neo y datos recientes de 8 m/s o más. Si faltan datos, no bloquea.')}
          disabled={!on}
        />
      )}
      <p class="pt-3 text-paper-3 text-sm">Weather data by Open-Meteo.com</p>
    </Section>
  )
}

function Aircraft({ traffic }: { traffic: Airspace['traffic'] }) {
  const on = useSlice('settings')?.values.traffic_enabled
  const [url, setUrl] = useState<string | null>(null)
  const [refused, setRefused] = useState<'url' | 'key'>()
  const send = (kind: 'url' | 'key', order: string, args: Record<string, unknown>) =>
    call<{ refused?: boolean } | null>(order, args)
      .then((answer) => setRefused(answer?.refused ? kind : undefined))
      .catch(() => {})
  return (
    <Section
      title={t('Otros aviones')}
      note={t('Los que emiten ADS-B cerca de ti. Informativo, no sustituye a mirar.')}
    >
      <Toggle
        of="traffic_enabled"
        title={t('Mostrar otros aviones')}
        detail={
          <span class={cx('flex items-center gap-1.5', TEXT[traffic.status.tone])}>
            <Icon name="radio-tower" size={16} />
            {traffic.status.text}
          </span>
        }
      />
      {(on || traffic.url || traffic.cloud) && (
        <>
          <div class="border-line border-b py-3">
            <Field
              label={t('Dirección de tu receptor')}
              placeholder="http://192.168.1.4/data/aircraft.json"
              hint={t('Un receptor ADS-B de tu red. Sin claves dentro de la dirección.')}
              error={refused === 'url' ? t('Esa dirección no se admite') : null}
              value={url ?? traffic.url}
              maxLength={512}
              inputMode="url"
              onInput={setUrl}
              onCommit={(next) => send('url', 'traffic.url', { url: next }).then(() => setUrl(null))}
            />
          </div>
          <Row
            title={t('Sin receptor, usar la nube de adsb.lol')}
            detail={t('Necesita una clave suya. Se envía tu posición redondeada, a 1 km.')}
          >
            <Switch
              label={t('Sin receptor, usar la nube de adsb.lol')}
              on={traffic.cloud}
              onChange={(next) => ask('traffic.cloud', { on: next })}
            />
          </Row>
          {traffic.cloud && (
            <div class="flex items-end gap-2 border-line border-b py-3">
              <Field
                label={t('Clave de la nube')}
                secret
                class="min-w-0 flex-1"
                value=""
                placeholder={traffic.hasKey ? t('Hay una clave guardada') : t('Pégala aquí')}
                hint={t('Se guarda en un archivo solo tuyo, fuera de los ajustes.')}
                error={refused === 'key' ? t('Eso no parece una clave') : null}
                maxLength={128}
                onCommit={(key) => key.trim() && send('key', 'traffic.key', { key })}
              />
              {traffic.hasKey && (
                <Button class="mb-6" onClick={() => send('key', 'traffic.key', { key: '' })}>
                  {t('Borrar la clave')}
                </Button>
              )}
            </div>
          )}
        </>
      )}
    </Section>
  )
}

/** Settings → Airspace: official zones, where the pilot is, weather and traffic. */
export default function Zones() {
  const airspace = useSlice('airspace')
  if (!airspace) return null
  return (
    <>
      <Official zones={airspace.zones} />
      <You pilot={airspace.pilot} />
      <Weather weather={airspace.weather} />
      <Aircraft traffic={airspace.traffic} />
    </>
  )
}
