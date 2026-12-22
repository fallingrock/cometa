import { ask, useSlice } from '../bridge/client'
import { Button } from '../kit/controls'
import { Page, Tabs } from '../kit/layout'
import { t } from '../lib/t'
import { Catalogue } from './Catalogue'
import { Live } from './Live'
import './types'

export default function VisionPage() {
  const vision = useSlice('vision')
  if (!vision) return <Page title={t('Visión')}>{null}</Page>
  const models = vision.tab === 'models'
  return (
    <Page
      bleed
      title={t('Visión')}
      tools={
        models && (
          <Button kind="quiet" icon="upload" onClick={() => ask('models.import')}>
            {t('Importar un modelo ONNX')}
          </Button>
        )
      }
      tabs={
        <Tabs
          label={t('Visión')}
          value={vision.tab}
          tabs={[
            { value: 'live', label: t('En directo') },
            { value: 'models', label: t('Modelos') },
          ]}
          onChange={(tab) => ask('vision.tab', { tab })}
        />
      }
    >
      <div class="absolute inset-0">{models ? <Catalogue /> : <Live vision={vision} />}</div>
    </Page>
  )
}
