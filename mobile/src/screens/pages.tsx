import { StackActions } from '@react-navigation/native'
import { useEffect, useState } from 'react'
import { StyleSheet, Text, TextInput } from 'react-native'
import type { Computer } from '../desk/computer'
import { nameOfPage, pageTyped, type PageLink } from '../desk/page-link'
import { openedBefore } from '../desk/pages'
import type { Session } from '../desk/types'
import { tr } from '../i18n'
import { nav } from '../nav'
import { useStyles, useTheme, type Theme } from '../theme'
import { Button } from '../ui/basics'
import { Card, Item } from '../ui/list'
import { closeSheet, openSheet } from '../ui/sheet'

/** Opens a page of a session. From another page it takes its place. */
export function openPage(computer: Computer, session: string, page: PageLink): void {
  const params = { computer: computer.id, session, address: nameOfPage(page) }
  const isOpen = nav.getCurrentRoute()?.name === 'Page'
  nav.dispatch(isOpen ? StackActions.replace('Page', params) : StackActions.push('Page', params))
}

export function openPages(computer: Computer, session: Session, now?: string): void {
  openSheet(tr('Open a page', '打开页面'), <Pages computer={computer} session={session} now={now} />)
}

/** What can be opened: something typed, what listens in the session, and what was opened before. */
function Pages({ computer, session, now = '' }: { computer: Computer; session: Session; now?: string }) {
  const s = useStyles(make)
  const theme = useTheme()
  const [text, setText] = useState(now)
  const [found, setFound] = useState<{ port: number; program: string }[]>([])
  const [before] = useState(() => openedBefore(computer.id, session.folder))
  useEffect(() => {
    // An older Karas knows of none. Whoever opens a page then is told so.
    computer.ask<{ ports: typeof found }>('pages', { session: session.id }).then(({ ports }) => setFound(ports), () => {})
  }, [computer, session.id])
  const typed = pageTyped(text)
  const open = (page: PageLink): void => {
    closeSheet()
    openPage(computer, session.id, page)
  }
  const elsewhere = /^https?:\/\//i.test(text.trim()) && !typed
  return (
    <>
      <TextInput
        style={s.field}
        value={text}
        onChangeText={setText}
        placeholder={tr('localhost:5173 or docs/page.html', 'localhost:5173 或 docs/page.html')}
        placeholderTextColor={theme.textMuted}
        accessibilityLabel={tr('Address', '地址')}
        autoCapitalize="none"
        autoCorrect={false}
        keyboardType="url"
        selectTextOnFocus
        returnKeyType="go"
        onSubmitEditing={() => typed && open(typed)}
      />
      {elsewhere && (
        <Text style={s.note}>
          {tr('Only pages of the computer itself open here.', '这里只能打开电脑本机上的页面。')}
        </Text>
      )}
      <Button label={tr('Open', '打开')} style={s.wide} disabled={!typed} onPress={() => typed && open(typed)} />
      {found.length > 0 && (
        <>
          <Text style={s.head}>{tr('Running in this session', '这个会话里正在运行')}</Text>
          <Card lines>
            {found.map(({ port, program }) => (
              <Item
                key={port}
                icon="Globe"
                title={`localhost:${port}`}
                end={program}
                onPress={() => open({ port, host: 'localhost', path: '/' })}
              />
            ))}
          </Card>
        </>
      )}
      {before.length > 0 && (
        <>
          <Text style={s.head}>{tr('Opened before', '以前打开过')}</Text>
          <Card lines>
            {before.map(({ address, title }) => (
              <Item
                key={address}
                icon={/^[^/]*:\d/.test(address) ? 'Globe' : 'FileText'}
                title={title || address}
                detail={title ? address : undefined}
                onPress={() => {
                  const page = pageTyped(address)
                  if (page) {
                    open(page)
                  }
                }}
              />
            ))}
          </Card>
        </>
      )}
    </>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    field: {
      minHeight: 48,
      paddingHorizontal: 16,
      paddingVertical: 12,
      borderRadius: 16,
      fontSize: 16,
      color: t.textPrimary,
      backgroundColor: t.composerControl
    },
    note: { marginTop: 8, marginHorizontal: 8, fontSize: 13, lineHeight: 18, color: t.textSecondary },
    wide: { marginTop: 12 },
    head: { marginTop: 18, marginBottom: 8, marginHorizontal: 8, fontSize: 13, fontWeight: '500', color: t.textSecondary }
  })
