import type { Nodes } from 'mdast'
import remarkFrontmatter from 'remark-frontmatter'
import remarkGfm from 'remark-gfm'
import remarkParse from 'remark-parse'
import { unified } from 'unified'
import { knowledgeName } from '../../../shared/bots/bot-knowledge'
import { guardMarkdownHtmlComments } from '../../../shared/markdown/markdown-html-comment-guard'
import { redactKnowledge, restrictedLabel } from './redact'

const markdown = unified().use(remarkParse).use(remarkFrontmatter).use(remarkGfm)

function plain(node: Nodes): string {
  if (node.type === 'text' || node.type === 'inlineCode') {
    return node.value
  }
  if (node.type === 'break') {
    return '\n'
  }
  if (!('children' in node)) {
    return ''
  }
  return node.children.map(plain).join(node.type === 'tableRow' ? ' | ' : '')
}

function* blocks(node: Nodes): Generator<Nodes> {
  const { type } = node
  if (
    type === 'root' ||
    type === 'blockquote' ||
    type === 'list' ||
    type === 'listItem' ||
    type === 'table'
  ) {
    for (const child of node.children) {
      yield* blocks(child)
    }
  } else if (
    type === 'heading' ||
    type === 'definition' ||
    type === 'paragraph' ||
    type === 'tableRow' ||
    type === 'yaml'
  ) {
    yield node
  }
}

function* visibleBlocks(input: string) {
  // A private key may span multiple Markdown blocks. Preserve the original source lines.
  const masked = input.replace(
    /-----BEGIN [A-Z ]+-----[\s\S]*?(?:-----END [A-Z ]+-----|$)/g,
    (key) => key.replace(/[^\r\n]/g, ' ')
  )
  // Escaping malformed comments could otherwise turn a hidden link into a live grant.
  if (guardMarkdownHtmlComments(masked).markdown !== masked) {
    return
  }
  let hiddenAt: number | undefined
  for (const node of blocks(markdown.parse(masked))) {
    if (hiddenAt !== undefined && (node.type !== 'heading' || node.depth > hiddenAt)) {
      continue
    }
    const text = node.type === 'yaml' ? node.value : plain(node)
    if (node.type === 'heading') {
      hiddenAt = restrictedLabel(text) || redactKnowledge(text) !== text ? node.depth : undefined
      if (hiddenAt !== undefined) {
        continue
      }
    }
    yield { node, text }
  }
}

function* links(
  node: Nodes,
  definitions: Map<string, string | null>
): Generator<{ url: string; label: string; line: number }> {
  if (node.type === 'link' || node.type === 'linkReference') {
    const url = node.type === 'link' ? node.url : definitions.get(node.identifier)
    if (url) {
      yield { url, label: plain(node).trim(), line: node.position?.start.line ?? 1 }
    }
  } else if ('children' in node) {
    for (const child of node.children) {
      yield* links(child, definitions)
    }
  }
}

function target(url: string) {
  if (url.length > 512) {
    return
  }
  let relative: string
  try {
    relative = decodeURIComponent(url.split('#', 1)[0]).replace(/^\.\//, '')
  } catch {
    return
  }
  if (!/\.md$/i.test(relative) || restrictedLabel(relative)) {
    return
  }
  const parts = relative.slice(0, -3).split('/')
  if (parts.some((part) => !knowledgeName.safeParse(part).success || /[. ]$/.test(part))) {
    return
  }
  const domain = parts.at(-1)
  if (!domain || /^readme$/i.test(domain)) {
    return
  }
  return { relative, domain }
}

export function domainKey(name: string): string {
  return name.normalize('NFC').toLowerCase()
}

type Link = { relative: string; title: string; keywords: string }

export function readmeIndex(input: string): Map<string, Link | null> {
  const index = new Map<string, Link | null>()
  const visible = [...visibleBlocks(input)]
  const definitions = new Map<string, string | null>()
  for (const { node } of visible) {
    if (node.type === 'definition') {
      definitions.set(node.identifier, definitions.has(node.identifier) ? null : node.url)
    }
  }
  let count = 0
  for (const { node, text } of visible) {
    if (node.type === 'yaml') {
      continue
    }
    const lines = text.split(/\r\n?|\n/)
    const entries = [...links(node, definitions)]
    for (const [i, { url, label, line }] of entries.entries()) {
      // Never grant a name until the entire index has been checked for collisions.
      if (++count > 512) {
        return new Map()
      }
      const file = target(url)
      if (!file || restrictedLabel(label)) {
        continue
      }
      const key = domainKey(file.domain)
      const entry = index.get(key)
      if (entry === undefined) {
        const title = label && redactKnowledge(label) === label ? label.slice(0, 120) : file.domain
        const sharedLine = entries[i - 1]?.line === line || entries[i + 1]?.line === line
        const context = lines[line - (node.position?.start.line ?? 1)] ?? ''
        const keywords =
          sharedLine || redactKnowledge(context) !== context ? '' : context.slice(0, 256)
        index.set(key, { relative: file.relative, title, keywords })
      } else if (entry?.relative !== file.relative) {
        index.set(key, null)
      }
    }
  }
  return index
}

type Section = { title: string; verifiedAt: string | null; version: string | null }
export type Passage = Section & { startLine: number; text: string }

const verification =
  /(?:last[ _-]?)?(?:verified(?:[ _-]?(?:at|on|date))?|checked|(?:核对|核实|验证|核验|复核)(?:日期|时间)?)[\s:：=「"']*(\d{4}-\d{2}-\d{2})\b/i
const release =
  /(?:\b(?:applicable[ _-]?)?version\b|(?:适用)?版本)[\s:：=「"']+([\p{L}\p{N}][\p{L}\p{N}.+_-]{0,63})/iu

function metadata(section: Section, text: string): void {
  const date = verification.exec(text)?.[1]
  if (date && Number.isFinite(Date.parse(date)) && new Date(date).toISOString().startsWith(date)) {
    section.verifiedAt = date
  }
  const version = release.exec(text)?.[1]
  if (version) {
    section.version = version
  }
}

export function passages(input: string, title: string): Passage[] {
  const result: Passage[] = []
  let withheldValue = false
  const base = { depth: 0, title, verifiedAt: null, version: null }
  const sections: (Section & { depth: number })[] = []
  for (const { node, text } of visibleBlocks(input)) {
    if (node.type === 'heading') {
      withheldValue = false
      while ((sections.at(-1) ?? base).depth >= node.depth) {
        sections.pop()
      }
      const section = {
        ...(sections.at(-1) ?? base),
        depth: node.depth,
        title: text.trim().slice(0, 120)
      }
      metadata(section, text)
      sections.push(section)
      continue
    }
    const section = sections.at(-1) ?? base
    const lines = text.split(/\r\n?|\n/)
    let paragraph: Passage | undefined
    for (const [index, line] of lines.entries()) {
      const value = line.trim()
      if (!value) {
        continue
      }
      if (withheldValue || redactKnowledge(value) !== value) {
        withheldValue = /[:=：]$/.test(value)
        paragraph = undefined
        continue
      }
      metadata(section, value)
      if (
        node.type === 'yaml' ||
        (/^(?:last[ _-]?|最后|最近)?(?:verified|checked|version|核对|核实|验证|核验|复核|适用版本|版本)/i.test(
          value
        ) &&
          (verification.test(value) || release.test(value)))
      ) {
        paragraph = undefined
        continue
      }
      if (paragraph && !/^\[?\d{4}-\d{2}-\d{2}/.test(value)) {
        paragraph.text += `\n${value}`
      } else {
        const { title, verifiedAt, version } = section
        paragraph = {
          title,
          verifiedAt,
          version,
          startLine: (node.position?.start.line ?? 1) + index,
          text: value
        }
        result.push(paragraph)
      }
    }
  }
  return result
}
