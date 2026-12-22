import { useEffect, useState } from 'preact/hooks'
import { ask } from '../bridge/client'
import { Button, Field, Select } from '../kit/controls'
import { Dialog } from '../kit/overlay'
import { msg, t } from '../lib/t'
import type { Assistant, Provider } from './types'

export const PROVIDERS: Record<Provider, string> = {
  none: msg('Ninguno'),
  ollama: 'Ollama',
  openai: 'OpenAI',
  anthropic: 'Anthropic',
  qdiv0: 'QDivZero',
  nan: 'NaN Builders',
}

/** Who answers: provider, key and model. The key is written here and never shown again. */
export function ProviderDialog({ of, onClose }: { of: Assistant; onClose: () => void }) {
  const [key, setKey] = useState('')
  const { provider, models } = of
  // What is being typed survives the updates that arrive meanwhile.
  const [model, setModel] = useState(of.model)
  useEffect(() => setModel(of.model), [of.model])
  const save = () => {
    if (!key.trim()) return
    ask('assistant.key', { key })
    setKey('')
  }
  const listed =
    models.list?.includes(of.model) || !of.model ? models.list : [of.model, ...(models.list ?? [])]
  return (
    <Dialog
      title={t('Proveedor de IA')}
      onClose={onClose}
      actions={
        <Button kind="primary" onClick={onClose}>
          {t('Listo')}
        </Button>
      }
    >
      <Select
        label={t('Proveedor')}
        value={provider}
        options={Object.entries(PROVIDERS).map(([value, label]) => ({
          value: value as Provider,
          label: t(label),
        }))}
        onChange={(to) => {
          setKey('')
          ask('assistant.provider', { to })
        }}
      />
      <p class="text-sm">
        {provider === 'none'
          ? t('Cometa solo contesta con lo que ya sabe: tiempo, espacio aéreo, tráfico y tus vuelos.')
          : provider === 'ollama'
            ? t('Un programa que se ejecuta en este equipo. Las preguntas no salen de él.')
            : t('Las preguntas van por internet a ~. Puede cobrarte por usarlo.', PROVIDERS[provider])}
      </p>
      {of.needsKey &&
        (of.hasKey ? (
          <div class="flex items-center gap-3">
            <p class="mr-auto text-mint text-sm">{t('Clave guardada en este equipo')}</p>
            <Button kind="quiet" onClick={() => ask('assistant.key.remove')}>
              {t('Quitar la clave')}
            </Button>
          </div>
        ) : (
          <div class="flex items-end gap-2">
            <Field
              label={t('Clave de API')}
              secret
              value={key}
              onInput={setKey}
              // Enter or leaving the field saves it: closing the dialog never drops a typed key.
              onCommit={save}
              class="min-w-0 flex-1"
            />
            <Button disabled={!key.trim()} onClick={save}>
              {t('Guardar la clave')}
            </Button>
          </div>
        ))}
      {provider !== 'none' && (
        <div class="grid gap-2 border-line border-t pt-4">
          <Field
            key={provider}
            label={t('Modelo')}
            value={model}
            placeholder={t('Escribe su nombre o elige de la lista')}
            onInput={setModel}
            onCommit={(id) => ask('assistant.model', { id })}
          />
          <div class="flex flex-wrap items-center gap-2">
            {listed?.length ? (
              <Select
                label={t('Modelos disponibles')}
                class="min-w-0 flex-1"
                value={of.model}
                options={[
                  ...(of.model ? [] : [{ value: '', label: t('Elige un modelo'), disabled: true }]),
                  ...listed.map((id) => ({ value: id, label: id })),
                ]}
                onChange={(id) => ask('assistant.model', { id })}
              />
            ) : null}
            <Button busy={models.loading} onClick={() => ask('assistant.models')}>
              {listed?.length ? t('Actualizar la lista') : t('Ver los modelos')}
            </Button>
          </div>
          {models.error && <p class="break-words text-red text-sm">{models.error}</p>}
          {models.list && !models.list.length && (
            <p class="text-amber text-sm">{t('El proveedor no ofrece ningún modelo.')}</p>
          )}
        </div>
      )}
    </Dialog>
  )
}
