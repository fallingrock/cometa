import { expect, it } from 'vitest'
import { blocks } from '../src/assistant/Markdown'

it('splits an answer into paragraphs, lists, titles and code', () => {
  expect(
    blocks('## Hoy\nViento flojo\ny cielo claro\n\n- uno\n- dos\n1. tres\n```\n<b>x</b>\n\n```\n'),
  ).toEqual([
    { kind: 'title', text: 'Hoy' },
    { kind: 'p', text: 'Viento flojo\ny cielo claro' },
    { kind: 'ul', items: ['uno', 'dos'] },
    { kind: 'ol', items: ['tres'] },
    { kind: 'code', text: '<b>x</b>\n' },
  ])
})
