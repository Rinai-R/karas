import { CameraView, useCameraPermissions } from 'expo-camera'
import * as Clipboard from 'expo-clipboard'
import { useEffect, useRef, useState } from 'react'
import { Linking, StyleSheet, Text, View } from 'react-native'
import { addComputer, useComputers } from '../desk/desks'
import { askToNotify, canStay } from '../desk/stay'
import { readInvite } from '../desk/invite'
import { tr } from '../i18n'
import type { RemoteInvite } from '../link/contract'
import { pairPhone } from '../link/pairing'
import { PairingAccountError } from '../link/pairing-wire'
import { nav, type PageProps } from '../nav'
import { setSettings } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { Button } from '../ui/basics'
import { Icon } from '../ui/icon'
import { Appear, Spinner } from '../ui/motion'
import { Page } from '../ui/page'
import { toast } from '../ui/sheet'

type Step =
  | { at: 'scan'; trouble?: string }
  | { at: 'asking'; server: string }
  | { at: 'digits'; server: string; digits: string }

function troubleOf(error: unknown): string {
  if (error instanceof PairingAccountError) {
    return tr(
      'This relay needs its account. Enter it on the computer, then scan again.',
      '这个中继需要账号，请在电脑上填好再扫一次。'
    )
  }
  const text = error instanceof Error ? error.message : ''
  return /expired/.test(text)
    ? tr('The code ran out. Show a new one on the computer.', '二维码已过期，请在电脑上重新显示。')
    : tr('Pairing did not work. Show a new code and try again.', '没有配对成功，请在电脑上重新显示二维码再试。')
}

export function PairPage(_: PageProps<'Pair'>) {
  const s = useStyles(make)
  const theme = useTheme()
  const [permission, ask] = useCameraPermissions()
  const first = useComputers().length === 0
  const [step, setStep] = useState<Step>({ at: 'scan' })
  const running = useRef<AbortController>(undefined)
  /** The camera tells the same code many times. */
  const taken = useRef('')

  useEffect(() => () => running.current?.abort(), [])

  const pair = async (invite: RemoteInvite): Promise<void> => {
    const controller = new AbortController()
    running.current?.abort()
    running.current = controller
    const server = invite.server.replace(/^https?:\/\//, '')
    setStep({ at: 'asking', server })
    try {
      const binding = await pairPhone(
        invite,
        (digits) => setStep({ at: 'digits', server, digits }),
        controller.signal
      )
      await addComputer(binding)
      // With the first one it is clear what for. Later it is found in the settings.
      if (canStay && first && (await askToNotify())) {
        setSettings({ notify: 'asks' })
      }
      toast(tr('Paired', '配对成功'))
      nav.goBack()
    } catch (error) {
      if (!controller.signal.aborted) {
        setStep({ at: 'scan', trouble: troubleOf(error) })
      }
    }
  }
  const take = (code: string): void => {
    if (code === taken.current) {
      return
    }
    taken.current = code
    const invite = readInvite(code)
    if (invite) {
      void pair(invite)
    } else {
      setStep({
        at: 'scan',
        trouble: tr('This is not a code from Karas.', '这不是 Karas 的配对码。')
      })
    }
  }
  const paste = async (): Promise<void> => {
    taken.current = ''
    take(await Clipboard.getStringAsync())
  }

  if (step.at === 'digits' || step.at === 'asking') {
    return (
      <Page title={tr('Pair a computer', '配对电脑')}>
        <View style={s.middle}>
          {step.at === 'asking' ? (
            <Spinner size={28} />
          ) : (
            <>
              <Text style={s.lead}>{tr('Enter this on the computer', '在电脑上输入这串数字')}</Text>
              <Appear from="below">
                <Text style={s.digits} selectable>
                  {step.digits.slice(0, 4)} {step.digits.slice(4)}
                </Text>
              </Appear>
              <View style={s.waiting}>
                <Spinner />
                <Text style={s.text}>{tr('Waiting for the computer…', '等待电脑确认…')}</Text>
              </View>
            </>
          )}
          <Text style={s.server}>{tr(`Through ${step.server}`, `通过 ${step.server}`)}</Text>
        </View>
      </Page>
    )
  }
  return (
    <Page title={tr('Pair a computer', '配对电脑')}>
      <View style={s.camera}>
        {permission?.granted ? (
          <CameraView
            style={StyleSheet.absoluteFill}
            facing="back"
            barcodeScannerSettings={{ barcodeTypes: ['qr'] }}
            onBarcodeScanned={({ data }) => take(data)}
          />
        ) : (
          <View style={s.ask}>
            <Icon name="QrCode" size={40} color={theme.textMuted} />
            <Text style={s.text}>
              {tr('The camera is used to scan the code, and for nothing else.', '相机只用来扫描二维码。')}
            </Text>
            <Button
              label={
                permission?.canAskAgain === false
                  ? tr('Open settings', '打开系统设置')
                  : tr('Allow the camera', '允许使用相机')
              }
              onPress={() =>
                void (permission?.canAskAgain === false ? Linking.openSettings() : ask())
              }
            />
          </View>
        )}
      </View>
      {!!step.trouble && (
        <Appear>
          <Text style={s.trouble}>{step.trouble}</Text>
        </Appear>
      )}
      <Text style={s.how}>
        {tr(
          'In Karas on your computer, open Settings > Remote control and show the code.',
          '在电脑上的 Karas 里打开「设置 > 远程控制」，点「显示配对码」。'
        )}
      </Text>
      <Button label={tr('Paste the code instead', '改用粘贴配对码')} quiet onPress={() => void paste()} />
    </Page>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    camera: {
      width: '100%',
      aspectRatio: 1,
      marginTop: 12,
      borderRadius: 28,
      overflow: 'hidden',
      backgroundColor: t.sheetGroup,
      borderWidth: 1,
      borderColor: t.floatingCardBorder
    },
    ask: { flex: 1, alignItems: 'center', justifyContent: 'center', gap: 16, padding: 28 },
    text: { fontSize: 14, lineHeight: 20, color: t.textSecondary, textAlign: 'center' },
    trouble: { marginTop: 16, fontSize: 14, lineHeight: 20, color: t.statusRed, textAlign: 'center' },
    how: { marginVertical: 18, fontSize: 15, lineHeight: 22, color: t.textPrimary, textAlign: 'center' },
    middle: { alignItems: 'center', paddingTop: 110, gap: 18 },
    lead: { fontSize: 17, lineHeight: 23, color: t.textPrimary },
    digits: {
      fontSize: 44,
      lineHeight: 54,
      fontWeight: '600',
      letterSpacing: 2,
      color: t.textPrimary,
      fontVariant: ['tabular-nums']
    },
    waiting: { flexDirection: 'row', alignItems: 'center', gap: 8 },
    server: { marginTop: 8, fontSize: 13, color: t.textMuted }
  })
