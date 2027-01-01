import * as Clipboard from 'expo-clipboard'
import { createContext, memo, useContext, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  Image,
  Linking,
  PixelRatio,
  Platform,
  ScrollView,
  StyleSheet,
  Text,
  View,
  useWindowDimensions,
  type LayoutChangeEvent,
  type StyleProp,
  type TextStyle,
  type ViewStyle
} from 'react-native'
import { keyOf } from '../desk/embed'
import { cutPages, pageIn, pageOfLink, type PageLink } from '../desk/page-link'
import type { Callout } from '../desk/reply'
import { sketchOf } from '../desk/sketches'
import type { Picture, Sketch } from '../desk/types'
import { tr } from '../i18n'
import { faint, useStyles, useTheme, type Theme } from '../theme'
import { Press } from './basics'
import { Icon, type IconName } from './icon'
import { columnsIn, inlineOf, metaOf, normalizeLink, readAnswer, words, type Node, type Token } from './marks'
import { Shown, openPicture, usePicture, type Album } from './picture'
import { toast } from './sheet'

/** The pictures of the message that is drawn, and where they are fetched from. Formulas and diagrams
 * are drawn there, too. */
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

/** How the tags look that a text is in. */
function tagged(token: Token, s: Styles): StyleProp<TextStyle> {
  const { tags = [] } = metaOf(token)
  const is = (...names: string[]): boolean => names.some((name) => tags.includes(name))
  return (
    tags.length > 0 && [
      is('b', 'strong') && s.strong,
      is('i', 'em') && s.em,
      is('u', 'ins') && s.underlined,
      is('s', 'del', 'strike') && s.struck,
      is('mark') && s.marked
    ]
  )
}

function inline(nodes: Node[], s: Styles): ReactNode[] {
  return nodes.map(({ token, children }, key) => {
    const { href } = metaOf(token)
    if (href) {
      return (
        <Link key={key} url={href} s={s}>
          <Text style={[token.type === 'code_inline' && s.code, tagged(token, s)]}>{token.content}</Text>
        </Link>
      )
    }
    switch (token.type) {
      case 'text':
        return cutPages(token.content).length > 1 || token.meta ? (
          <Named key={key} text={token.content} s={s} style={tagged(token, s)} />
        ) : (
          token.content
        )
      case 'math_inline':
        return (
          <Text key={key} style={s.formula}>
            {token.content}
          </Text>
        )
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
        return <Named key={key} text={token.content} s={s} style={[s.code, tagged(token, s)]} whole />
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

/** Scrolls sideways if it is wide, and fades where there is more, on whatever it stands. Only Android
 * does, and at both ends wherever it is, so this tells it where. */
function Sideways({ style, contentContainerStyle, onLayout, children }: {
  style?: StyleProp<ViewStyle>
  contentContainerStyle?: StyleProp<ViewStyle>
  onLayout?: (event: LayoutChangeEvent) => void
  children: ReactNode
}) {
  const at = useRef({ room: 0, wide: 0, by: 0 })
  const [hides, setHides] = useState({ start: false, end: false })
  const look = (now: Partial<typeof at.current>): void => {
    Object.assign(at.current, now)
    const { room, wide, by } = at.current
    const next = { start: by > 1, end: room > 0 && by < wide - room - 1 }
    setHides((was) => (was.start === next.start && was.end === next.end ? was : next))
  }
  return (
    <ScrollView
      horizontal
      showsHorizontalScrollIndicator={false}
      fadingEdgeLength={{ start: hides.start ? 32 : 0, end: hides.end ? 32 : 0 }}
      style={style}
      contentContainerStyle={contentContainerStyle}
      onLayout={(event) => {
        look({ room: event.nativeEvent.layout.width })
        onLayout?.(event)
      }}
      onContentSizeChange={(wide) => look({ wide })}
      onScroll={(event) => look({ by: event.nativeEvent.contentOffset.x })}
      // Android drops those in between, also the one where it comes to rest.
      scrollEventThrottle={16}
    >
      {children}
    </ScrollView>
  )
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
  return (
    <View style={s.block}>
      {!!language && !diff && <Text style={s.language}>{language}</Text>}
      <Sideways contentContainerStyle={[s.blockText, !!language && !diff && s.under]}>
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
      </Sideways>
      <CopyCode text={text} style={s.copy} />
    </View>
  )
}

/** A formula or a diagram, drawn by the computer. Its source stands there until it comes, and for
 * good where it can't: an older computer doesn't draw, and not everything can be read. */
function Sketched({ kind, source }: { kind: Sketch['kind']; source: string }) {
  const album = useContext(AlbumContext)
  const theme = useTheme()
  const ratio = PixelRatio.get()
  const picture = useMemo(() => {
    const isMath = kind === 'math'
    return sketchOf({
      kind,
      source,
      dark: theme.isDark,
      ink: theme.textPrimary,
      ground: theme.chatPanel,
      size: isMath ? 18 * theme.text : 0,
      scale: isMath ? ratio : ratio * theme.text
    })
  }, [kind, source, theme, ratio])
  const text = <Code text={source} language={kind === 'math' ? 'latex' : kind} />
  return album && picture ? <Fetched album={album} picture={picture} ratio={ratio} without={text} /> : text
}

function Fetched({ album, picture, ratio, without }: {
  album: Album
  picture: Picture
  ratio: number
  without: ReactNode
}) {
  const s = useStyles(make)
  const [got] = usePicture(album, picture)
  const { kind, source } = picture.sketch!
  if (!got?.uri || !got.size) {
    return without
  }
  const size = { width: got.size.width / ratio, height: got.size.height / ratio }
  const name = { math: tr('Formula', '公式'), mermaid: tr('Diagram', '图表'), svg: tr('Drawing', '图形') }[kind]
  return (
    <View style={[s.block, kind === 'math' && s.formulaBlock]}>
      {kind !== 'math' && <Text style={s.language}>{kind}</Text>}
      <Sideways style={kind === 'math' && s.grow} contentContainerStyle={s.drawn}>
        <Press
          onPress={() => openPicture(album, { ...picture, ...size }, name)}
          accessibilityRole="imagebutton"
          accessibilityLabel={`${name}: ${source}`}
        >
          <Image source={{ uri: got.uri }} style={size} />
        </Press>
      </Sideways>
      <CopyCode text={source} style={kind === 'math' ? s.copyBeside : s.copy} />
    </View>
  )
}

const CALLOUTS: Record<Callout, { icon: IconName; title: () => string; color: (theme: Theme) => string }> = {
  note: { icon: 'Info', title: () => tr('Note', '说明'), color: (t) => t.actionText },
  tip: { icon: 'Lightbulb', title: () => tr('Tip', '提示'), color: (t) => t.statusGreen },
  important: {
    icon: 'MessageSquareWarning',
    title: () => tr('Important', '重要'),
    color: (t) => (t.isDark ? '#b794f4' : '#7c3aed')
  },
  warning: { icon: 'TriangleAlert', title: () => tr('Warning', '注意'), color: (t) => t.agentWorking },
  caution: { icon: 'ShieldAlert', title: () => tr('Caution', '小心'), color: (t) => t.statusRed },
  insight: { icon: 'Sparkles', title: () => tr('Insight', '洞察'), color: (t) => (t.isDark ? '#5ccfe6' : '#0e7490') }
}

function Note({ callout, title, s, children }: {
  callout: Callout
  title: Token | undefined
  s: Styles
  children: ReactNode
}) {
  const theme = useTheme()
  const look = CALLOUTS[callout]
  const color = look.color(theme)
  return (
    <View style={[s.note, { backgroundColor: faint(color, 0.08), borderColor: faint(color, 0.3) }]}>
      <View style={s.noteHead}>
        <View style={s.noteIcon}>
          <Icon name={look.icon} size={16} color={color} />
        </View>
        <Text style={[s.text, s.strong, s.grow, { color }]} selectable>
          {title ? inline(inlineOf({ token: title, children: [] }), s) : look.title()}
        </Text>
      </View>
      {children}
    </View>
  )
}

/** What a list item begins with. */
function Mark({ token, number, s }: { token: Token; number: number | undefined; s: Styles }) {
  const theme = useTheme()
  const { done } = metaOf(token)
  if (done !== undefined) {
    return (
      <View
        style={[s.task, done && { backgroundColor: theme.statusGreen, borderColor: theme.statusGreen }]}
        accessible
        accessibilityRole="checkbox"
        accessibilityState={{ checked: done, disabled: true }}
      >
        {done && <Icon name="Check" size={11} weight={3.5} color={theme.chatCanvas} />}
      </View>
    )
  }
  return number === undefined ? <View style={s.dot} /> : <Text style={s.number}>{token.meta ?? `${number}.`}</Text>
}

function CopyCode({ text, style }: { text: string; style: StyleProp<ViewStyle> }) {
  const theme = useTheme()
  const copy = (): void => {
    void Clipboard.setStringAsync(text)
    toast(tr('Copied', '已复制'))
  }
  return (
    <Press style={style} onPress={copy} accessibilityLabel={tr('Copy', '复制')}>
      <Icon name="Copy" size={15} color={theme.textMuted} />
    </Press>
  )
}

/** The size of the letters in a table, and the room after a cell. */
const CELL = 14.5
const CELL_APART = 14

const alignOf = (cell: Token): TextStyle['textAlign'] =>
  /text-align:(center|right)/.exec(cell.attrGet('style') ?? '')?.[1] as TextStyle['textAlign']

/** How wide the words of a cell are, in heights of its letters. */
const wide = (text: string): number =>
  [...text].reduce((sum, c) => sum + (c.charCodeAt(0) > 0x2e80 ? 1 : 0.57), 0)

function Table({ node, s }: { node: Node; s: Styles }) {
  const theme = useTheme()
  const { width, fontScale } = useWindowDimensions()
  // Nearly right until it is laid out, so that nothing jumps.
  const [room, setRoom] = useState(width - 36)
  const rows = node.children.flatMap((part) => part.children)
  const letter = CELL * theme.text * fontScale
  const asks: number[] = []
  const least: number[] = []
  for (const row of rows) {
    row.children.forEach((cell, at) => {
      const text = words(inlineOf(cell.children[0]))
      const word = Math.max(0, ...(text.match(/[^\s\u2e80-\uffff]+/g) ?? []).map(wide))
      asks[at] = Math.max(asks[at] ?? 56, (wide(text) + 0.8) * letter + CELL_APART)
      // Five Chinese letters, or a word if that isn't too long.
      least[at] = Math.max(least[at] ?? 0, Math.min(10, Math.max(5, word + 0.5)) * letter + CELL_APART)
    })
  }
  const widths = columnsIn(room, asks, least)
  return (
    <Sideways style={s.table} onLayout={(event) => setRoom(event.nativeEvent.layout.width)}>
      <View>
        {rows.slice(0, node.most).map((row, at) => (
          <View key={at} style={[s.tableRow, at > 0 && s.tableLine]}>
            {row.children.map((cell, column) => (
              <Text
                key={column}
                style={[
                  s.cell,
                  at === 0 && s.cellHead,
                  { width: widths[column], textAlign: alignOf(cell.token) }
                ]}
                selectable
              >
                {inline(inlineOf(cell.children[0]), s)}
              </Text>
            ))}
          </View>
        ))}
      </View>
    </Sideways>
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
              <Mark token={item.token} number={token.type === 'bullet_list_open' ? undefined : start + at} s={s} />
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
    case 'callout_open':
      return (
        <Note callout={metaOf(token).callout!} title={metaOf(token).title} s={s}>
          {blocks()}
        </Note>
      )
    case 'math_block':
      return metaOf(token).closed ? (
        <Sketched kind="math" source={token.content} />
      ) : (
        <Code text={token.content} language="latex" />
      )
    case 'fence':
    case 'code_block': {
      const text = token.content.replace(/\n$/, '')
      const language = token.info.trim().split(/\s/)[0]
      const kind = language?.toLowerCase()
      // Only once it is whole, or there would be another with each word.
      return (kind === 'mermaid' || kind === 'svg') && metaOf(token).closed && !node.most ? (
        <Sketched kind={kind} source={text} />
      ) : (
        <Code text={text} language={language} lines={node.most} />
      )
    }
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
    underlined: { textDecorationLine: 'underline' },
    marked: { backgroundColor: faint(t.agentWorking, 0.28) },
    formula: { fontStyle: 'italic', color: t.actionText },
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
    drawn: { flexGrow: 1, justifyContent: 'center' },
    formulaBlock: { flexDirection: 'row', alignItems: 'center' },
    copyBeside: { width: 36, alignSelf: 'stretch', alignItems: 'center', justifyContent: 'center' },
    note: { marginVertical: 6, paddingHorizontal: 12, paddingVertical: 7, borderRadius: 14, borderWidth: 1 },
    noteHead: { flexDirection: 'row', gap: 8 },
    noteIcon: { height: 26 * t.text, justifyContent: 'center' },
    task: {
      width: 15,
      height: 15,
      marginTop: 5.5 * t.text,
      alignItems: 'center',
      justifyContent: 'center',
      borderRadius: 4,
      borderWidth: 1.5,
      borderColor: t.textMuted
    },
    table: { marginVertical: 6 },
    tableRow: { flexDirection: 'row' },
    tableLine: { borderTopWidth: 1, borderTopColor: t.borderSubtle },
    cell: { paddingRight: CELL_APART, paddingVertical: 9, fontSize: CELL * t.text, lineHeight: 20 * t.text, color: t.textPrimary },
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
