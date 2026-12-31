import { useState } from 'react'
import { Image, StyleSheet, Text, View } from 'react-native'
import { DRAWN, PICKED } from '../desk/markup'
import type { Notes } from '../desk/types'
import { tr } from '../i18n'
import { faint, useStyles, useTheme, type Theme } from '../theme'
import { Press } from '../ui/basics'
import { Icon } from '../ui/icon'
import { Chevron } from '../ui/motion'
import { Shown, type Album } from '../ui/picture'

type On = Notes['pictures'][number]

/** How many notes on a picture show before the rest is asked for, as on the computer. */
const FEW = 4
/** One that is wider for its height has its notes below it. */
const WIDE = 1.3

/** A picture that is still on the phone. */
function Own({ uri }: { uri: string }) {
  const s = useStyles(make)
  const [aspect, setAspect] = useState(0.65)
  return (
    <Image
      source={{ uri }}
      style={[s.own, { aspectRatio: aspect }]}
      onLoad={({ nativeEvent: { source } }) => source.height && setAspect(source.width / source.height)}
    />
  )
}

function Line({ line: { number, text, was, drawn } }: { line: On['lines'][number] }) {
  const s = useStyles(make)
  const gone = text === null
  return (
    <View style={[s.line, gone && s.faint]}>
      <View style={[s.disc, { backgroundColor: drawn ? DRAWN : PICKED }]}>
        <Text style={s.number}>{number}</Text>
      </View>
      <View style={s.grow}>
        {!gone && (
          <Text style={[s.words, !text && s.muted]} selectable>
            {text || tr('See the picture', '见图中标记')}
          </Text>
        )}
        {was !== null && <Text style={s.was}>{was || tr('See the picture', '见图中标记')}</Text>}
        {gone && <Text style={s.small}>{tr('Taken back', '已撤回')}</Text>}
      </View>
    </View>
  )
}

function Picture({ on, album, files }: { on: On; album?: Album; files?: string[] }) {
  const s = useStyles(make)
  const theme = useTheme()
  const [whole, setWhole] = useState(false)
  const [told, setTold] = useState(false)
  const { name, lines, places } = on
  const picture = album?.pictures[on.picture ?? -1]
  const uri = files?.[on.picture ?? -1]
  const wide = !!picture?.width && !!picture.height && picture.width / picture.height > WIDE
  // One more line would take as much room as saying so.
  const shown = whole || lines.length <= FEW + 1 ? lines : lines.slice(0, FEW)
  const title = name.startsWith('/') ? name.slice(name.lastIndexOf('/') + 1) : name
  return (
    <View style={wide ? s.below : s.beside}>
      {(picture || uri) && (
        <View style={!wide && s.narrow}>
          {picture ? <Shown album={album!} picture={picture} alt="" label={title} width="100%" /> : <Own uri={uri!} />}
        </View>
      )}
      <View style={[s.list, !wide && s.grow]}>
        <Text style={s.small} numberOfLines={1}>
          {title}
        </Text>
        {shown.map((line) => (
          <Line key={line.number} line={line} />
        ))}
        {shown.length < lines.length && (
          <Press style={s.more} onPress={() => setWhole(true)}>
            <Text style={s.small}>{tr(`${lines.length - FEW} more`, `还有 ${lines.length - FEW} 条`)}</Text>
            <Icon name="ChevronDown" size={13} color={theme.textMuted} />
          </Press>
        )}
        {places.length > 0 && (
          <Press style={s.more} onPress={() => setTold(!told)} accessibilityState={{ expanded: told }}>
            <Text style={s.small}>{tr('Details for the agent', '给智能体的定位信息')}</Text>
            <Chevron open={told} size={13} />
          </Press>
        )}
        {told &&
          places.map((place, at) => (
            <Text key={at} style={s.small} selectable>
              {`${lines[at]?.number}. ${place}`}
            </Text>
          ))}
      </View>
    </View>
  )
}

/** Notes on pictures as one message, as the computer shows them. `files` are the pictures while only
 * the phone has them. */
export function NotesCard({ notes, album, files, waiting }: {
  notes: Notes
  album?: Album
  files?: string[]
  waiting?: string
}) {
  const s = useStyles(make)
  const theme = useTheme()
  return (
    <View style={s.mine}>
      <View style={[s.card, !!waiting && s.faint]}>
        {notes.follows !== null && (
          <View style={s.head}>
            <Icon name="Pencil" size={14} color={theme.textSecondary} />
            <Text style={s.changed}>{tr('Changed notes', '修改了批注')}</Text>
          </View>
        )}
        {!!notes.opinion && (
          <Text style={s.opinion} selectable>
            {notes.opinion}
          </Text>
        )}
        {notes.pictures.map((on, at) => (
          <Picture key={at} on={on} album={album} files={files} />
        ))}
      </View>
      {!!waiting && <Text style={s.waiting}>{waiting}</Text>}
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    mine: { alignItems: 'flex-end', marginTop: 18, marginBottom: 14 },
    card: {
      width: '94%',
      gap: 14,
      padding: 12,
      borderRadius: 20,
      borderWidth: StyleSheet.hairlineWidth,
      borderColor: faint(t.textPrimary, 0.13),
      backgroundColor: t.chatUserSurface
    },
    faint: { opacity: 0.6 },
    waiting: { marginVertical: 4, marginRight: 6, fontSize: 12, lineHeight: 16, color: t.textMuted },
    head: { flexDirection: 'row', alignItems: 'center', gap: 7 },
    changed: { fontSize: 14 * t.text, lineHeight: 19 * t.text, fontWeight: '500', color: t.textPrimary },
    opinion: { paddingHorizontal: 2, fontSize: 16 * t.text, lineHeight: 24 * t.text, color: t.textPrimary },
    beside: { flexDirection: 'row', alignItems: 'flex-start', gap: 12 },
    below: { gap: 8 },
    narrow: { width: '38%' },
    // As high above its first line as a picture has room above it.
    list: { gap: 8, paddingTop: 8 },
    own: { width: '100%', marginVertical: 8, borderRadius: 12 },
    line: { flexDirection: 'row', alignItems: 'flex-start', gap: 8 },
    disc: {
      width: 20,
      height: 20,
      marginTop: (21 * t.text - 20) / 2,
      borderRadius: 10,
      alignItems: 'center',
      justifyContent: 'center'
    },
    number: { fontSize: 11.5, lineHeight: 15, fontWeight: '600', color: '#ffffff' },
    words: { fontSize: 15 * t.text, lineHeight: 21 * t.text, color: t.textPrimary },
    muted: { color: t.textMuted },
    was: { fontSize: 13.5 * t.text, lineHeight: 19 * t.text, textDecorationLine: 'line-through', color: t.textMuted },
    small: { flexShrink: 1, fontSize: 12.5 * t.text, lineHeight: 17 * t.text, color: t.textMuted },
    more: { flexDirection: 'row', alignItems: 'center', gap: 4, minHeight: 32 }
  })
