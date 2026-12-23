import { useLayoutEffect, useRef, useState } from 'preact/hooks'
import { ask, call, useSlice } from '../bridge/client'
import { Button, Switch } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Note, Page } from '../kit/layout'
import { Dialog } from '../kit/overlay'
import { cx } from '../lib/format'
import { msg, t } from '../lib/t'
import { Markdown } from './Markdown'
import { PROVIDERS, ProviderDialog } from './ProviderDialog'
import type { Assistant } from './types'
import { Talk, VoiceSetup, Wave } from './Voice'

const SHARED = [
  {
    what: 'telemetry',
    title: msg('Estado del vuelo'),
    detail: msg('Batería, altura, enlace y posición aproximada'),
  },
  { what: 'archive', title: msg('Tus vuelos'), detail: msg('El último informe y los avistamientos') },
  { what: 'history', title: msg('La conversación'), detail: msg('Las preguntas y respuestas anteriores') },
] as const

/** A question on the thread: the last one is where the pilot is. */
function Question({ text, last }: { text: string; last: boolean }) {
  return (
    <h2 class="relative break-words pl-7 font-semibold text-lg">
      <span
        class={cx('absolute top-2 left-0.5 size-2.5 rotate-45 border-2 border-flare', last && 'bg-flare')}
      />
      {text}
    </h2>
  )
}

function Talked({ of }: { of: Assistant }) {
  const scroll = useRef<HTMLDivElement>(null)
  // Follow the answer unless the pilot has gone up to read.
  const follow = useRef(true)
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs when there is something new to see
  useLayoutEffect(() => {
    const el = scroll.current
    if (el && follow.current) el.scrollTop = el.scrollHeight
  }, [of.messages.length, of.partial, of.error, of.needsProvider])
  const lastMine = of.messages.findLastIndex((m) => m.mine)
  return (
    <div
      ref={scroll}
      class="min-h-0 flex-1 overflow-y-auto px-8 compact:px-5"
      onScroll={(event) => {
        const el = event.currentTarget
        follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40
      }}
    >
      <div class="mx-auto flex min-h-full max-w-170 flex-col pb-4" aria-live="polite">
        {of.messages.map((message, i) =>
          message.mine ? (
            // biome-ignore lint/suspicious/noArrayIndexKey: the history only grows or empties
            <div key={i} class="pt-7 first:pt-4">
              <Question text={message.text} last={i === lastMine} />
            </div>
          ) : (
            // biome-ignore lint/suspicious/noArrayIndexKey: the history only grows or empties
            <div key={i} class="pt-2 pl-7 text-md">
              <Markdown text={message.text} />
            </div>
          ),
        )}
        {of.partial != null && (
          <div class="pt-2 pl-7 text-md">
            {of.partial ? (
              <Markdown text={of.partial} />
            ) : (
              <p class="flex items-center gap-2 text-paper-2">
                <Icon name="loader-circle" class="animate-spin" />
                {t('Pensando…')}
              </p>
            )}
          </div>
        )}
      </div>
    </div>
  )
}

/** Nothing asked yet: four questions Cometa can answer by itself. */
function Start({ of }: { of: Assistant }) {
  return (
    <div class="min-h-0 flex-1 overflow-y-auto px-8 compact:px-5">
      <div class="mx-auto flex min-h-full max-w-170 flex-col justify-end pb-3">
        <h2 class="display pb-1 text-d3 compact:text-d2">{t('Pregunta por tu vuelo')}</h2>
        <p class="pb-6 text-paper-2 compact:pb-3">
          {t('El tiempo, el espacio aéreo, el tráfico y tus vuelos los contesta Cometa sin salir de aquí.')}
        </p>
        <ul>
          {of.prompts.map((prompt) => (
            <li key={prompt} class="border-line border-b first:border-t last:border-b-0">
              <button
                type="button"
                onClick={() => ask('assistant.send', { text: prompt })}
                class="group flex min-h-18 w-full items-center gap-4 py-2 text-left compact:min-h-14"
              >
                <span class="size-2.5 shrink-0 rotate-45 border-2 border-line-2 group-hover:border-flare group-hover:bg-flare group-focus-visible:border-flare group-focus-visible:bg-flare" />
                <span class="display text-d2 text-paper-2 group-hover:text-paper group-focus-visible:text-paper compact:text-d1">
                  {prompt}
                </span>
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  )
}

function Ask({ of, text, setText }: { of: Assistant; text: string; setText: (text: string) => void }) {
  const { voice } = of
  const busy = of.partial != null
  const talking = voice.state === 'listening' || voice.state === 'transcribing'
  const send = () => {
    if (!text.trim() || busy) return
    ask('assistant.send', { text })
    setText('')
  }
  return (
    <div class="shrink-0 px-8 pb-6 compact:px-5 compact:pb-4">
      <div class="mx-auto max-w-170">
        {of.needsProvider && (
          <div class="pb-2">
            <Note
              tone="info"
              title={t('Esa pregunta necesita un proveedor de IA')}
              action={<ProviderButton of={of} label={t('Elegir')} />}
            >
              {t('Aquí solo contesto sobre el tiempo, el espacio aéreo, el tráfico y tus vuelos.')}
            </Note>
          </div>
        )}
        {/* By the field: it can be about a question that never joined the chat. */}
        {of.error && (
          <p class="flex gap-2 pb-1 text-amber" role="alert">
            <Icon name="triangle-alert" class="mt-0.5 shrink-0" />
            <span class="min-w-0 break-words">{of.error.text}</span>
          </p>
        )}
        <Wave voice={voice} />
        <form
          class="flex gap-2 pt-1"
          onSubmit={(event) => {
            event.preventDefault()
            send()
          }}
        >
          <span class="cut cut-8 edge flex h-11 min-w-0 flex-1 bg-plate-2 focus-within:bg-plate-3">
            <input
              type="text"
              aria-label={t('Tu pregunta')}
              placeholder={
                voice.state === 'listening'
                  ? t('Te escucho…')
                  : voice.state === 'transcribing'
                    ? t('Entendiendo lo que has dicho…')
                    : t('Pregunta sobre tu vuelo')
              }
              maxLength={2000}
              autocomplete="off"
              value={text}
              class="w-full min-w-0 bg-transparent px-4"
              onInput={(event) => setText(event.currentTarget.value)}
            />
          </span>
          {voice.on && voice.compiled && voice.model === 'ready' && !voice.flying && <Talk voice={voice} />}
          {busy ? (
            <Button icon="circle-stop" onClick={() => ask('assistant.stop')}>
              {t('Detener')}
            </Button>
          ) : (
            <Button
              type="submit"
              kind="primary"
              icon="arrow-up"
              label={t('Preguntar')}
              disabled={!text.trim() || talking}
            />
          )}
        </form>
        <p class="min-h-6 pt-1 text-amber text-sm" role="status">
          {voice.on ? voice.note : ''}
        </p>
      </div>
    </div>
  )
}

/** Opens the provider dialog; it lives with the button that was pressed. */
function ProviderButton({ of, label }: { of: Assistant; label: string }) {
  const [open, setOpen] = useState(false)
  return (
    <>
      <Button onClick={() => setOpen(true)}>{label}</Button>
      {open && <ProviderDialog of={of} onClose={() => setOpen(false)} />}
    </>
  )
}

/** What leaves this computer, and who answers. */
function Aside({ of, question }: { of: Assistant; question: string }) {
  const [sent, setSent] = useState<string | null>(null)
  const { provider } = of
  const out = provider !== 'none' && provider !== 'ollama'
  return (
    <aside class="flex w-80 shrink-0 flex-col gap-7 overflow-y-auto border-line border-l px-6 pb-6 compact:w-72 compact:gap-5 compact:px-5 tight:w-auto tight:flex-none tight:overflow-visible tight:border-t tight:border-l-0 tight:pt-5">
      <section class="grid grid-cols-1 gap-2">
        <h2 class="font-semibold text-md">{t('Qué puede ver')}</h2>
        <p class="flex gap-3 text-paper-2 text-sm">
          <Icon
            name={out ? 'globe' : 'laptop'}
            class={cx('mt-0.5 shrink-0', out ? 'text-ice' : 'text-mint')}
          />
          <span>
            {provider === 'none'
              ? t('Cometa contesta aquí mismo. No sale nada de este equipo.')
              : provider === 'ollama'
                ? t('Contesta Ollama, en este equipo. No sale nada de él.')
                : t('Tu pregunta va por internet a ~, con lo que marques aquí.', PROVIDERS[provider])}
          </span>
        </p>
        {provider !== 'none' && (
          <>
            <ul>
              {SHARED.map(({ what, title, detail }) => (
                <li key={what} class="flex items-center gap-3 border-line border-b py-2">
                  <div class="min-w-0 flex-1">
                    <div class="font-medium">{t(title)}</div>
                    <div class="text-paper-2 text-sm">{t(detail)}</div>
                  </div>
                  <Switch
                    label={t(title)}
                    on={of.share[what]}
                    onChange={(on) => ask('assistant.share', { what, on })}
                  />
                </li>
              ))}
            </ul>
            <Button
              kind="quiet"
              icon="scan-eye"
              class="-ml-4.5 justify-self-start"
              onClick={async () => {
                setSent((await call<{ text: string }>('assistant.preview', { text: question })).text)
              }}
            >
              {t('Ver lo que se envía')}
            </Button>
          </>
        )}
      </section>
      <section class="grid grid-cols-1 gap-2">
        <h2 class="font-semibold text-md">{t('Quién contesta')}</h2>
        <div class="flex items-center gap-3">
          <div class="min-w-0 flex-1">
            <div class="truncate font-medium">
              {provider === 'none' ? t('Solo Cometa') : PROVIDERS[provider]}
            </div>
            {provider !== 'none' && (
              <div class={cx('truncate text-sm', of.ready ? 'text-paper-2' : 'text-amber')}>
                {of.needsKey && !of.hasKey ? t('Falta la clave') : of.model || t('Falta elegir el modelo')}
              </div>
            )}
          </div>
          <ProviderButton of={of} label={provider === 'none' ? t('Añadir IA') : t('Cambiar')} />
        </div>
      </section>
      <VoiceSetup voice={of.voice} />
      {sent != null && (
        <Dialog
          title={t('Esto es lo que se enviaría')}
          wide
          onClose={() => setSent(null)}
          actions={
            <Button autofocus onClick={() => setSent(null)}>
              {t('Cerrar')}
            </Button>
          }
        >
          <pre class="select-text whitespace-pre-wrap break-words font-mono text-sm">{sent}</pre>
        </Dialog>
      )}
    </aside>
  )
}

export default function AssistantPage() {
  const of = useSlice('assistant')
  const [text, setText] = useState('')
  const empty = of && !of.messages.length && of.partial == null
  return (
    <Page
      title={t('Asistente')}
      bleed
      tools={
        of && !empty ? (
          <Button
            kind="quiet"
            icon="rotate-ccw"
            disabled={of.partial != null}
            onClick={() => ask('assistant.clear')}
          >
            {t('Empezar de cero')}
          </Button>
        ) : null
      }
    >
      {of && (
        <div class="flex h-full tight:flex-col tight:overflow-y-auto">
          <div class="flex min-w-0 flex-1 flex-col tight:h-full tight:flex-none">
            {empty ? <Start of={of} /> : <Talked of={of} />}
            <Ask of={of} text={text} setText={setText} />
          </div>
          <Aside of={of} question={text} />
        </div>
      )}
    </Page>
  )
}
