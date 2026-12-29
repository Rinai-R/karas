import type { ReactNode } from 'react'
import { ScrollView, StyleSheet, Text, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { tr } from '../i18n'
import { nav } from '../nav'
import { useStyles, type Theme } from '../theme'
import { Backdrop, GlassButton } from './basics'

export function Back() {
  return <GlassButton icon="ChevronLeft" label={tr('Back', '返回上一级')} onPress={() => nav.goBack()} />
}

/** The bar on top: something at its start, a name in the middle, and something at its end. */
export function Bar({ start, children, end }: { start?: ReactNode; children?: ReactNode; end?: ReactNode }) {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  return (
    <View style={[s.bar, { paddingTop: insets.top + 8 }]}>
      <View style={s.side}>{start}</View>
      <View style={s.middle}>{children}</View>
      <View style={s.side}>{end}</View>
    </View>
  )
}

/** A page behind a name, with a way back. */
export function Page({ title, end, children }: { title?: string; end?: ReactNode; children: ReactNode }) {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  return (
    <View style={s.page}>
      <Backdrop />
      <Bar start={<Back />} end={end}>
        {!!title && (
          <Text style={s.title} numberOfLines={1}>
            {title}
          </Text>
        )}
      </Bar>
      <ScrollView
        contentContainerStyle={[s.content, { paddingBottom: insets.bottom + 32 }]}
        keyboardShouldPersistTaps="handled"
        showsVerticalScrollIndicator={false}
      >
        {children}
      </ScrollView>
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    page: { flex: 1 },
    bar: { flexDirection: 'row', alignItems: 'center', gap: 8, paddingHorizontal: 16, paddingBottom: 8 },
    side: { minWidth: 44 },
    middle: { flex: 1, minWidth: 0, alignItems: 'center' },
    title: { fontSize: 17, lineHeight: 22, fontWeight: '600', color: t.textPrimary },
    content: { paddingHorizontal: 16 }
  })
