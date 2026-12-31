import * as Clipboard from 'expo-clipboard'
import { createContext, memo, useContext, useMemo, useState, type ReactNode } from 'react'
import { Linking, Platform, ScrollView, StyleSheet, Text, View, type StyleProp, type TextStyle } from 'react-native'
import { keyOf } from '../desk/embed'
import { cutPages, pageIn, pageOfLink, type PageLink } from '../desk/page-link'
import type { Picture } from '../desk/types'
import { tr } from '../i18n'
import { useStyles, useTheme, type Theme } from '../theme'
import { Press } from './basics'
import { Icon } from './icon'
import { inlineOf, normalizeLink, readAnswer, words, type Node, type Token } from './marks'
import { Shown, openPicture, type Album } from './picture'
import { toast } from './sheet'

/** The pictures of the message that is drawn, and where they are fetched from. */
export const AlbumContext = createContext<Album | undefined>(undefined)

/** Opens a page of the computer that is named in the text, where that is possible. */
export const PageContext = createContext<((page: PageLink) => void) | undefined>(undefined)

/** What the computer told of the picture a token stands for. It tells of none on the web, and an
 * older one of none at all. */
function told(token: Token, album: Album | undefined): Picture | undefined {
  if (token.type !== 'image' || !album?.pictures.length) {
    return undefined
  }
  const key = keyOf(token.attrGet('src') ?? '', normalizeLink)
  return album.pictures.find((picture) => picture.src && keyOf(picture.src, normalizeLink) === key)
}

export const MONO = Platform.select({ ios: 'Menlo', default: 'monospace' })

function openLink(url: string): void {
  if (/^(https?|mailto):/i.test(url)) {
    void Linking.openURL(url)
  } else {
    void Clipboard.setStringAsync(url)
    toast(tr('Copied', '已复制'))
  }
}

type Styles = ReturnType<typeof make>

function Link({ url, s, children }: { url: string; s: Styles; children: ReactNode }) {
  const open = useContext(PageContext)
  const page = open && pageOfLink(url)
  return (
    <Text style={s.link} accessibilityRole="link" onPress={() => (page ? open(page) : openLink(url))}>
      {children}
    </Text>
  )
}

/** Text that may name pages, or be the name of one if it is `whole`. */
function Named({ text, s, style, whole }: { text: string; s: Styles; style?: StyleProp<TextStyle>; whole?: boolean }) {
  const open = useContext(PageContext)
  const parts = !open ? [text] : whole ? ['', text] : cutPages(text)
  return (
    <Text style={style}>
      {parts.map((part, at) => {
        const page = at % 2 ? pageIn(part) : undefined
        return page ? (
          <Text key={at} style={s.link} accessibilityRole="link" onPress={() => open!(page)}>
            {part}
          </Text>
        ) : (
          part
        )
      })}
    </Text>
  )
}

function inline(nodes: Node[], s: Styles): ReactNode[] {
  return nodes.map(({ token, children }, key) => {
    switch (token.type) {
      case 'text':
        return cutPages(token.content).length > 1 ? <Named key={key} text={token.content} s={s} /> : token.content
      case 'mention':
        return (
          <Text key={key} style={s.mention}>
            {token.content}
          </Text>
        )
      case 'softbreak':
      case 'hardbreak':
        return '\n'
      case 'code_inline':
        return <Named key={key} text={token.content} s={s} style={s.code} whole />
      case 'strong_open':
        return (
          <Text key={key} style={s.strong}>
            {inline(children, s)}
          </Text>
        )
      case 'em_open':
        return (
          <Text key={key} style={s.em}>
            {inline(children, s)}
          </Text>
        )
      case 's_open':
        return (
          <Text key={key} style={s.struck}>
            {inline(children, s)}
          </Text>
        )
      case 'link_open':
        return (
          <Link key={key} url={token.attrGet('href') ?? ''} s={s}>
            {inline(children, s)}
          </Link>
        )
      case 'image':
        return <NamedPicture key={key} token={token} s={s} />
      default:
        return token.content
    }
  })
}

/** A picture by its name, where none can be shown. */
function NamedPicture({ token, s }: { token: Token; s: Styles }) {
  const album = useContext(AlbumContext)
  const picture = told(token, album)
  const url = token.attrGet('src') ?? ''
  const name = token.content || (/^data:/i.test(url) ? tr('Image', '图片') : url)
  return (
    <Text style={s.link} onPress={() => (picture ? openPicture(album!, picture, token.content) : openLink(url))}>
      {name}
    </Text>
  )
}

const isGap = ({ token }: Node): boolean =>
  token.type === 'softbreak' || token.type === 'hardbreak' || (token.type === 'text' && !token.content.trim())

/** Words, and the pictures between them, which each stand on a line of their own. */
function Flow({ nodes, s, style, most }: { nodes: Node[]; s: Styles; style: StyleProp<TextStyle>; most?: number }) {
  const album = useContext(AlbumContext)
  const lines = (part: Node[], key?: number): ReactNode => (
    <Text key={key} style={style} selectable numberOfLines={most}>
      {inline(part, s)}
    </Text>
  )
  if (!nodes.some((node) => told(node.token, album))) {
    return lines(nodes)
  }
  const parts: (Node[] | Node)[] = []
  for (const node of nodes) {
    const last = parts.at(-1)
    if (told(node.token, album)) {
      parts.push(node)
    } else if (Array.isArray(last)) {
      last.push(node)
    } else if (!isGap(node)) {
      parts.push([node])
    }
  }
  return parts.map((part, key) => {
    if (!Array.isArray(part)) {
      const { token } = part
      return <Shown key={key} album={album!} picture={told(token, album)!} alt={token.content} width={token.attrGet('width') ?? ''} />
    }
    while (isGap(part.at(-1)!)) {
      part.pop()
    }
    return lines(part, key)
  })
}

/** Code that can be copied, and scrolls sideways if it is wide. `most` is how high it gets, and
 * `lines` how many of its lines show. */
export function Code({ text, language, most, lines }: {
  text: string
  language?: string
  most?: number
  lines?: number
}) {
  const s = useStyles(make)
  const theme = useTheme()
  const diff = language === 'diff'
  const shown = text.split('\n', lines)
  const copy = (): void => {
    void Clipboard.setStringAsync(text)
    toast(tr('Copied', '已复制'))
  }
  return (
    <View style={s.block}>
      {!!language && !diff && <Text style={s.language}>{language}</Text>}
      <ScrollView
        horizontal
        showsHorizontalScrollIndicator={false}
        contentContainerStyle={[s.blockText, !!language && !diff && s.under]}
      >
        <ScrollView style={!!most && { maxHeight: most }} nestedScrollEnabled scrollEnabled={!!most}>
          <Text style={s.mono} selectable>
            {diff
              ? shown.map((line, at) => (
                  <Text
                    key={at}
                    style={
                      line.startsWith('+')
                        ? { color: theme.chatDiffAdded }
                        : line.startsWith('-')
                          ? { color: theme.chatDiffRemoved }
                          : undefined
                    }
                  >
                    {line + '\n'}
                  </Text>
                ))
              : shown.join('\n')}
          </Text>
        </ScrollView>
      </ScrollView>
      <Press style={s.copy} onPress={copy} accessibilityLabel={tr('Copy', '复制')}>
        <Icon name="Copy" size={15} color={theme.textMuted} />
      </Press>
    </View>
  )
}

function Table({ node, s }: { node: Node; s: Styles }) {
  const [room, setRoom] = useState(0)
  const rows = node.children.flatMap((part) => part.children)
  // As wide as its words, within bounds.
  const widths: number[] = []
  for (const row of rows) {
    row.children.forEach((cell, at) => {
      const text = words(inlineOf(cell.children[0]))
      const wide = [...text].reduce((sum, c) => sum + (c.charCodeAt(0) > 0x2e80 ? 15 : 8.2), 26)
      widths[at] = Math.min(240, Math.max(widths[at] ?? 56, wide))
    })
  }
  // A narrow one takes all the room there is.
  const spread = Math.max(1, room / widths.reduce((sum, width) => sum + width, 0))
  return (
    <ScrollView
      horizontal
      showsHorizontalScrollIndicator={false}
      style={s.table}
      onLayout={(event) => setRoom(event.nativeEvent.layout.width)}
    >
      <View>
        {rows.slice(0, node.most).map((row, at) => (
          <View key={at} style={[s.tableRow, at > 0 && s.tableLine]}>
            {row.children.map((cell, column) => (
              <Text
                key={column}
                style={[s.cell, at === 0 && s.cellHead, { width: (widths[column] ?? 56) * spread }]}
                selectable
              >
                {inline(inlineOf(cell.children[0]), s)}
              </Text>
            ))}
          </View>
        ))}
      </View>
    </ScrollView>
  )
}

function Block({ node, s, tight, first }: { node: Node; s: Styles; tight?: boolean; first?: boolean }): ReactNode {
  const { token, children } = node
  const blocks = (close?: boolean) =>
    children.map((child, at) => <Block key={at} node={child} s={s} tight={close} />)
  switch (token.type) {
    case 'paragraph_open':
      return (
        <Flow
          nodes={inlineOf(children[0])}
          s={s}
          style={[s.text, !tight && s.apart, first && s.first]}
          most={node.most}
        />
      )
    case 'heading_open':
      return (
        <Text
          style={[s.text, s.heading, token.tag === 'h1' && s.h1, token.tag === 'h2' && s.h2, first && s.first]}
          selectable
          numberOfLines={node.most}
        >
          {inline(inlineOf(children[0]), s)}
        </Text>
      )
    case 'bullet_list_open':
    case 'ordered_list_open': {
      const start = Number(token.attrGet('start') ?? 1)
      return (
        <View style={[!tight && s.apart, first && s.first]}>
          {children.map((item, at) => (
            <View key={at} style={s.listItem}>
              {token.type === 'bullet_list_open' ? (
                <View style={s.dot} />
              ) : (
                <Text style={s.number}>{item.token.meta ?? `${start + at}.`}</Text>
              )}
              <View style={s.grow}>
                {item.children.map((child, k) => (
                  <Block key={k} node={child} s={s} tight />
                ))}
              </View>
            </View>
          ))}
        </View>
      )
    }
    case 'blockquote_open':
      return <View style={s.quote}>{blocks()}</View>
    case 'fence':
    case 'code_block':
      return (
        <Code text={token.content.replace(/\n$/, '')} language={token.info.trim().split(/\s/)[0]} lines={node.most} />
      )
    case 'table_open':
      return <Table node={node} s={s} />
    case 'hr':
      return <View style={s.rule} />
    case 'inline':
      return <Flow nodes={inlineOf(node)} s={s} style={s.text} />
    default:
      return children.length ? <>{blocks()}</> : <Text style={s.text}>{token.content}</Text>
  }
}

export const Markdown = memo(function Markdown({ text, names }: { text: string; names?: string[] }) {
  const s = useStyles(make)
  const nodes = useMemo(() => readAnswer(text, names), [text, names])
  return (
    <>
      {nodes.map((node, at) => (
        <Block key={at} node={node} s={s} />
      ))}
    </>
  )
})

/** What another session sent. */
export function LetterText({ nodes }: { nodes: Node[] }) {
  const s = useStyles(makeQuiet)
  return (
    <View>
      {nodes.map((node, at) => (
        <Block key={at} node={node} s={s} first={!at} />
      ))}
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    text: { fontSize: 16 * t.text, lineHeight: 26 * t.text, color: t.textPrimary },
    apart: { marginVertical: 5 },
    first: { marginTop: 0 },
    heading: { marginTop: 16, marginBottom: 4, fontWeight: '600', fontSize: 16.5 * t.text },
    h1: { fontSize: 20 * t.text, lineHeight: 29 * t.text },
    h2: { fontSize: 18 * t.text, lineHeight: 27 * t.text },
    strong: { fontWeight: '600' },
    em: { fontStyle: 'italic' },
    struck: { textDecorationLine: 'line-through' },
    link: { color: t.actionText },
    mention: { fontWeight: '500', color: t.actionText },
    // Without a ground: Android would fill the whole height of the line.
    code: { fontFamily: MONO, fontSize: 14.5 * t.text, color: t.inlineCodeText },
    listItem: { flexDirection: 'row', gap: 10, marginVertical: 2 },
    dot: {
      width: 5,
      height: 5,
      marginLeft: 4,
      marginRight: 3,
      marginTop: 10.5 * t.text,
      borderRadius: 3,
      backgroundColor: t.textMuted
    },
    number: {
      minWidth: 18,
      fontSize: 16 * t.text,
      lineHeight: 26 * t.text,
      color: t.textSecondary,
      fontVariant: ['tabular-nums']
    },
    quote: { marginVertical: 6, paddingLeft: 12, borderLeftWidth: 2, borderLeftColor: t.floatingCardBorder },
    rule: { height: 1, marginVertical: 14, backgroundColor: t.separator },
    block: { marginVertical: 8, borderRadius: 14, backgroundColor: t.chatPanel, overflow: 'hidden' },
    language: { paddingLeft: 14, height: 38, lineHeight: 38, fontFamily: MONO, fontSize: 12.5, color: t.textMuted },
    blockText: { padding: 14, paddingRight: 44 },
    under: { paddingTop: 0, paddingRight: 14 },
    mono: { fontFamily: MONO, fontSize: 13 * t.text, lineHeight: 20 * t.text, color: t.textPrimary },
    copy: {
      position: 'absolute',
      right: 0,
      top: 0,
      width: 40,
      height: 40,
      alignItems: 'center',
      justifyContent: 'center'
    },
    table: { marginVertical: 6 },
    tableRow: { flexDirection: 'row' },
    tableLine: { borderTopWidth: 1, borderTopColor: t.borderSubtle },
    cell: { paddingRight: 14, paddingVertical: 9, fontSize: 14.5 * t.text, lineHeight: 20 * t.text, color: t.textPrimary },
    cellHead: { fontSize: 13 * t.text, color: t.textSecondary }
  })

/** For what another session sent: its lines are as close as those of plain text. */
const makeQuiet = (t: Theme): Styles => {
  const text = { fontSize: 16 * t.text, lineHeight: 24 * t.text }
  const s = make(t)
  return {
    ...s,
    text: { ...s.text, ...text },
    number: { ...s.number, ...text },
    dot: { ...s.dot, marginTop: 9.5 * t.text },
    heading: { ...s.heading, marginTop: 10, marginBottom: 0 }
  }
}
