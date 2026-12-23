import type { ComponentChildren } from 'preact'

export type Block = { kind: 'p' | 'title' | 'code'; text: string } | { kind: 'ul' | 'ol'; items: string[] }

const ITEM = /^\s*(?:([-*+])|(\d+)[.)])\s+(.*)$/

/** The little of Markdown that answers use: paragraphs, lists, titles and code. */
export function blocks(source: string): Block[] {
  const out: Block[] = []
  let open: Block | undefined
  let fence = false
  for (const line of source.split('\n')) {
    if (line.trimStart().startsWith('```')) {
      fence = !fence
      open = undefined
      if (fence) out.push({ kind: 'code', text: '' })
      continue
    }
    if (fence) {
      const code = out.at(-1) as { text: string }
      code.text += code.text ? `\n${line}` : line
      continue
    }
    const item = ITEM.exec(line)
    const title = /^#{1,6}\s+(.*)$/.exec(line)
    if (item) {
      const kind = item[1] ? 'ul' : 'ol'
      if (open?.kind !== kind) {
        open = { kind, items: [] }
        out.push(open)
      }
      ;(open as { items: string[] }).items.push(item[3] ?? '')
    } else if (title) {
      out.push({ kind: 'title', text: title[1] ?? '' })
      open = undefined
    } else if (!line.trim()) open = undefined
    else if (open?.kind === 'p') open.text += `\n${line}`
    else {
      open = { kind: 'p', text: line }
      out.push(open)
    }
  }
  return out
}

/** `**bold**` and `` `code` ``. Everything stays text: nothing the model writes becomes HTML. */
export function inline(text: string): ComponentChildren[] {
  return text.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((part, i) => {
    if (part.startsWith('**') && part.endsWith('**'))
      // biome-ignore lint/suspicious/noArrayIndexKey: the pieces never move
      return <strong key={i}>{inline(part.slice(2, -2))}</strong>
    if (part.startsWith('`') && part.endsWith('`'))
      return (
        // biome-ignore lint/suspicious/noArrayIndexKey: the pieces never move
        <code key={i} class="bg-plate-3 px-1 font-mono text-sm">
          {part.slice(1, -1)}
        </code>
      )
    return part
  })
}

export function Markdown({ text }: { text: string }) {
  return (
    <div class="grid select-text gap-3 break-words">
      {blocks(text).map((block, i) => {
        if ('items' in block) {
          const List = block.kind
          return (
            // biome-ignore lint/suspicious/noArrayIndexKey: an answer only grows at the end
            <List key={i} class={block.kind === 'ul' ? 'list-disc pl-5' : 'list-decimal pl-5'}>
              {block.items.map((item, n) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: an answer only grows at the end
                <li key={n}>{inline(item)}</li>
              ))}
            </List>
          )
        }
        if (block.kind === 'code')
          return (
            // biome-ignore lint/suspicious/noArrayIndexKey: an answer only grows at the end
            <pre key={i} class="overflow-x-auto bg-plate-2 p-3 font-mono text-sm">
              {block.text}
            </pre>
          )
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: an answer only grows at the end
          <p key={i} class={block.kind === 'title' ? 'font-semibold' : 'whitespace-pre-wrap'}>
            {inline(block.text)}
          </p>
        )
      })}
    </div>
  )
}
