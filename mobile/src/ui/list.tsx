import { Children, Fragment, type ReactNode } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import { useStyles, useTheme, type Theme } from '../theme'
import { Waits } from './avatar'
import { Press } from './basics'
import { Icon, type IconName } from './icon'
import { Chevron, Fold } from './motion'

/** Rows on one ground. Lines between them start where the words do: past an icon, or with `text`
 * at the row's edge. */
export function Card({ children, lines }: { children: ReactNode; lines?: boolean | 'text' }) {
  const s = useStyles(make)
  const rows = Children.toArray(children)
  return (
    <View style={s.card}>
      {rows.map((row, at) => (
        <Fragment key={at}>
          {lines && at > 0 && <View style={[s.line, lines === 'text' && s.textLine]} />}
          {row}
        </Fragment>
      ))}
    </View>
  )
}

/** The name of a group. `action` is a small button at its end. */
export function Heading({
  title,
  count,
  action,
  onAction
}: {
  title: string
  count?: number
  action?: string
  onAction?: () => void
}) {
  const s = useStyles(make)
  const theme = useTheme()
  return (
    <View style={s.heading}>
      <Text style={s.headingText}>{title}</Text>
      {count !== undefined && <Text style={s.count}>{count}</Text>}
      {action && (
        <Press style={s.action} onPress={onAction}>
          <Icon name="Plus" size={15} color={theme.actionText} />
          <Text style={s.actionText}>{action}</Text>
        </Press>
      )}
    </View>
  )
}

/** A group that folds. What waits inside is marked at its name then. */
export function FoldingGroup({
  title,
  count,
  open,
  waiting,
  onToggle,
  children
}: {
  title: string
  count: number
  open: boolean
  waiting: boolean
  onToggle: () => void
  children: ReactNode
}) {
  const s = useStyles(make)
  return (
    <View style={s.group}>
      <Press style={s.folding} onPress={onToggle} accessibilityState={{ expanded: open }}>
        <Text style={s.headingText}>{title}</Text>
        <Text style={s.count}>{count}</Text>
        {!open && waiting && <Waits />}
        <View style={s.grow} />
        <Chevron open={open} />
      </Press>
      <Fold open={open}>
        <View style={s.card}>{children}</View>
      </Fold>
    </View>
  )
}

/** A row that leads somewhere or says something. */
export function Item({
  icon,
  face,
  title,
  detail,
  end,
  danger,
  chevron = true,
  onPress
}: {
  icon?: IconName
  face?: ReactNode
  title: string
  detail?: string
  end?: ReactNode
  danger?: boolean
  chevron?: boolean
  onPress?: () => void
}) {
  const s = useStyles(make)
  const theme = useTheme()
  return (
    <Press style={[s.item, !detail && s.short]} lights onPress={onPress} disabled={undefined}>
      {face ?? (
        <View style={s.well}>
          {icon && <Icon name={icon} size={18} color={danger ? theme.statusRed : theme.wellInk} />}
        </View>
      )}
      <View style={s.grow}>
        <Text style={[s.label, danger && s.red]} numberOfLines={1}>
          {title}
        </Text>
        {!!detail && (
          <Text style={s.preview} numberOfLines={1}>
            {detail}
          </Text>
        )}
      </View>
      {typeof end === 'string' ? <Text style={s.count}>{end}</Text> : end}
      {chevron && onPress && <Icon name="ChevronRight" size={16} color={theme.textMuted} />}
    </Press>
  )
}

/** A conversation in a list: a face, who it is, the time and the last words. */
export function Line({
  face,
  title,
  preview,
  previewColor,
  time,
  dim,
  end,
  onPress
}: {
  face: ReactNode
  title: string
  preview: string
  previewColor?: string
  time: string
  dim?: boolean
  /** Lies under the time, over the end of the row, and takes its taps. */
  end?: ReactNode
  onPress: () => void
}) {
  const s = useStyles(make)
  return (
    <View style={dim && s.dim}>
      <Press style={s.lineRow} lights onPress={onPress}>
        {face}
        <View style={s.grow}>
          <View style={s.top}>
            <Text style={[s.label, s.grow]} numberOfLines={1}>
              {title}
            </Text>
            <Text style={s.count}>{time}</Text>
          </View>
          <Text
            style={[s.preview, !!end && s.short2, !!previewColor && { color: previewColor }]}
            numberOfLines={1}
          >
            {preview}
          </Text>
        </View>
      </Press>
      {end}
    </View>
  )
}

export function Nothing({ children }: { children: string }) {
  const s = useStyles(make)
  return <Text style={s.nothing}>{children}</Text>
}

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    card: { backgroundColor: t.sheetGroup, borderRadius: 16, overflow: 'hidden' },
    line: { height: 1, marginLeft: 60, backgroundColor: t.separator },
    textLine: { marginLeft: 16 },
    heading: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 7,
      marginTop: 22,
      marginBottom: 8,
      paddingHorizontal: 16,
      minHeight: 21
    },
    headingText: { fontSize: 16, lineHeight: 21, fontWeight: '600', color: t.textPrimary },
    count: { fontSize: 13, lineHeight: 17, color: t.textMuted },
    action: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 4,
      marginLeft: 'auto',
      marginVertical: -8,
      paddingVertical: 8,
      paddingLeft: 14
    },
    actionText: { fontSize: 14, fontWeight: '500', color: t.actionText },
    group: { marginBottom: 8 },
    folding: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 7,
      minHeight: 44,
      paddingHorizontal: 16,
      paddingTop: 6
    },
    item: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 12,
      minHeight: 60,
      paddingHorizontal: 16,
      paddingVertical: 8
    },
    short: { minHeight: 52 },
    well: {
      width: 32,
      height: 32,
      borderRadius: 10,
      alignItems: 'center',
      justifyContent: 'center',
      backgroundColor: t.iconWellFill
    },
    label: { fontSize: 16, lineHeight: 21, fontWeight: '500', color: t.textPrimary },
    red: { color: t.statusRed },
    preview: { marginTop: 2, fontSize: 14, lineHeight: 19, color: t.textSecondary },
    short2: { marginRight: 40 },
    lineRow: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 12,
      minHeight: 64,
      paddingHorizontal: 16,
      paddingVertical: 8
    },
    top: { flexDirection: 'row', alignItems: 'center', gap: 8 },
    dim: { opacity: 0.55 },
    nothing: { paddingHorizontal: 16, paddingVertical: 18, fontSize: 14, color: t.textSecondary }
  })
