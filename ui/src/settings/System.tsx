import type { ComponentChildren } from 'preact'
import { useState } from 'preact/hooks'
import { inline } from '../assistant/Markdown'
import { ask, call, useSlice } from '../bridge/client'
import { Button, Choices } from '../kit/controls'
import { Icon } from '../kit/Icon'
import { Row, Section } from '../kit/layout'
import { Dialog } from '../kit/overlay'
import { cx } from '../lib/format'
import { LANGUAGES, msg, t } from '../lib/t'
import { percent } from './parts'
import { Amount, Choice, Toggle } from './Setting'
import type { System as State, Values } from './types'

const STAGE: Record<State['update']['stage'], string> = {
  idle: msg('Sin comprobar'),
  checking: msg('Buscando en GitHub…'),
  current: msg('Tienes la última versión'),
  available: msg('Hay una versión nueva: ~'),
  installing: msg('Descargando la ~…'),
  installed: msg('La ~ está instalada. Reinicia para usarla'),
  failed: msg('No se pudo actualizar'),
}

const POWER: { value: Values['performance']; label: string; detail: string }[] = [
  {
    value: 'saver',
    label: msg('Ahorro'),
    detail: msg('La visión mira 4 imágenes por segundo: avisa hasta medio segundo más tarde.'),
  },
  {
    value: 'balanced',
    label: msg('Equilibrado'),
    detail: msg('La visión mira 12 imágenes por segundo, o 4 si cuenta copas.'),
  },
  {
    value: 'max',
    label: msg('Máximo'),
    detail: msg('Visión y simulador, sin descansos. Es lo que más batería gasta.'),
  },
]

/** The little of Markdown that the release notes and the licences use. */
function Prose({ text }: { text: string }) {
  const blocks: ComponentChildren[] = []
  for (const [i, block] of text.split(/\n{2,}|\n(?=\s*(?:- |#))/).entries()) {
    const line = block
      .trim()
      .replace(/\n\s*/g, ' ')
      .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    if (!line) continue
    if (line.startsWith('#'))
      blocks.push(
        <h3 key={i} class="pt-2 font-semibold text-paper">
          {inline(line.replace(/^#+\s*/, ''))}
        </h3>,
      )
    else if (line.startsWith('- '))
      blocks.push(
        <p key={i} class="pl-4 -indent-4">
          – {inline(line.slice(2))}
        </p>,
      )
    else blocks.push(<p key={i}>{inline(line)}</p>)
  }
  return (
    <div class="selectable grid gap-2 break-words [&_strong]:font-medium [&_strong]:text-paper">{blocks}</div>
  )
}

type Paper = { title: string; body: string }

/** Release notes or licences: a list of titles that open in place. */
function Papers({ title, papers, onClose }: { title: string; papers: Paper[]; onClose: () => void }) {
  return (
    <Dialog title={title} wide onClose={onClose} actions={<Button onClick={onClose}>{t('Cerrar')}</Button>}>
      {papers.map((paper, i) => (
        <details key={paper.title} open={i === 0} class="group border-line border-b">
          <summary class="flex min-h-11 cursor-default list-none items-center gap-2 font-medium text-paper">
            <Icon name="chevron-right" size={18} class="transition-transform group-open:rotate-90" />
            {paper.title}
          </summary>
          <div class="pb-4">
            <Prose text={paper.body} />
          </div>
        </details>
      ))}
    </Dialog>
  )
}

function Update({ system }: { system: State }) {
  const { update, version } = system
  const { stage } = update
  const tone =
    stage === 'failed'
      ? 'text-red'
      : stage === 'available' || stage === 'installed'
        ? 'text-amber'
        : 'text-paper-2'
  return (
    <figure class="grid gap-2 border-line border-b pt-6 pb-5 compact:pt-4">
      <figcaption class="display text-d4 compact:text-d3">Cometa {version}</figcaption>
      <p class={cx('font-medium', tone)} role="status">
        {t(STAGE[stage], update.version ?? '')}
        {stage === 'failed' && update.detail && `: ${update.detail}`}
      </p>
      {stage === 'available' && update.detail && (
        <div class="max-h-40 overflow-y-auto text-paper-2 text-sm">
          <Prose text={update.detail} />
        </div>
      )}
      {update.blocker && (stage === 'available' || stage === 'installed') && (
        <p class="text-amber text-sm">{update.blocker}</p>
      )}
      {update.from_source && (
        <p class="text-paper-3 text-sm">{t('En este sistema, compila Cometa desde el código fuente.')}</p>
      )}
      <div class="flex flex-wrap gap-2 pt-1">
        {stage === 'available' && update.installs && (
          <Button
            kind="primary"
            icon="download"
            disabled={!!update.blocker}
            onClick={() => ask('system.install')}
          >
            {t('Actualizar a la ~', update.version ?? '')}
          </Button>
        )}
        {stage === 'installed' && (
          <Button
            kind="primary"
            icon="refresh-cw"
            disabled={!!update.blocker}
            onClick={() => ask('system.restart')}
          >
            {t('Reiniciar ahora')}
          </Button>
        )}
        {update.guide && (
          <Button kind="primary" icon="external-link" onClick={() => ask('system.guide')}>
            {t('Cómo actualizar en Mac')}
          </Button>
        )}
        <Button
          icon="refresh-cw"
          busy={stage === 'checking' || stage === 'installing'}
          onClick={() => ask('system.check')}
        >
          {t('Buscar actualizaciones')}
        </Button>
      </div>
    </figure>
  )
}

export default function System() {
  const system = useSlice('system')
  const power = useSlice('settings')?.values.performance
  const [papers, setPapers] = useState<{ title: string; papers: Paper[] } | null>(null)
  const [about, setAbout] = useState<string[] | null>(null)
  if (!system) return null
  const notes = () =>
    call<{ versions: Paper[] }>('system.notes').then((found) =>
      setPapers({ title: t('Novedades'), papers: found.versions }),
    )
  const licences = () =>
    call<{ papers: Paper[] }>('system.licences').then((found) =>
      setPapers({ title: t('Licencias'), papers: found.papers }),
    )
  const languages = ['system', ...Object.keys(LANGUAGES)]
  return (
    <div class="max-w-190">
      <Update system={system} />
      <Toggle
        of="check_updates"
        title={t('Buscar al abrir Cometa')}
        detail={t('GitHub ve tu dirección IP.')}
      />
      <Section title={t('Rendimiento')}>
        <Choice
          of="performance"
          title={t('Modo de energía')}
          detail={t(POWER.find(({ value }) => value === power)?.detail ?? '')}
          options={POWER.map(({ value, label }) => ({ value, label: t(label) }))}
        />
      </Section>
      <Section title={t('Idioma y tamaño')}>
        <div id="language">
          <Choices
            class="grid grid-cols-4 gap-1 py-3 tight:grid-cols-2"
            label={t('Idioma')}
            value={system.language}
            options={languages}
            onChange={(to) => ask('system.language', { to })}
            each={(_, here) =>
              cx(
                'cut cut-8 flex min-h-11 items-center justify-center px-3 py-1 text-center font-medium transition-colors',
                here
                  ? 'bg-plate-3 shadow-[inset_0_-2px_var(--color-paper)]'
                  : 'bg-plate text-paper-2 hover:text-paper',
              )
            }
          >
            {(tag) => (
              <span lang={tag === 'system' ? undefined : tag}>
                {tag === 'system' ? t('El del equipo') : LANGUAGES[tag as keyof typeof LANGUAGES]}
              </span>
            )}
          </Choices>
        </div>
        <Amount of="ui_zoom" title={t('Tamaño de la interfaz')} format={percent} />
        <Toggle
          of="reduced_motion"
          title={t('Reducir el movimiento')}
          detail={system.motion_forced ? t('El sistema ya lo pide.') : t('Sin fundidos ni desplazamientos.')}
          disabled={system.motion_forced}
        />
      </Section>
      <Section title={t('Sobre Cometa')}>
        <Row id="notes" title={t('Novedades')}>
          <Button onClick={notes}>{t('Ver')}</Button>
        </Row>
        <Row id="licences" title={t('Licencias')}>
          <Button onClick={licences}>{t('Ver')}</Button>
        </Row>
        <Row id="manual" title={t('Manual de uso')} detail={t('Se abre en el navegador.')}>
          <Button icon="external-link" onClick={() => ask('system.manual')}>
            {t('Abrir')}
          </Button>
        </Row>
        <Row id="source" title={t('Código fuente')} detail="github.com/josete734/cometa">
          <Button icon="external-link" onClick={() => ask('system.source')}>
            {t('Abrir')}
          </Button>
        </Row>
        <Row
          id="folder"
          title={t('Datos de Cometa')}
          detail={t('Ajustes, registros y vuelos guardados en este equipo.')}
        >
          <Button
            kind="quiet"
            onClick={() => call<{ lines: string[] }>('system.about').then((found) => setAbout(found.lines))}
          >
            {t('Detalles')}
          </Button>
          <Button icon="folder-open" onClick={() => ask('system.folder')}>
            {t('Abrir la carpeta')}
          </Button>
        </Row>
        {about && (
          <pre class="selectable overflow-x-auto pt-3 font-mono text-paper-2 text-sm">{about.join('\n')}</pre>
        )}
        <div class="pt-6">
          <Button kind="quiet" icon="log-out" onClick={() => ask('system.quit')}>
            {t('Salir de Cometa')}
          </Button>
        </div>
      </Section>
      {papers && <Papers title={papers.title} papers={papers.papers} onClose={() => setPapers(null)} />}
    </div>
  )
}
