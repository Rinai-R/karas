import {
  ExpoSpeechRecognitionModule as speech,
  useSpeechRecognitionEvent,
  type ExpoSpeechRecognitionErrorCode
} from 'expo-speech-recognition'
import { getLocales } from 'expo-localization'
import { useEffect, useRef, useState } from 'react'
import { Platform } from 'react-native'
import { tr } from '../i18n'
import { getSettings } from '../settings'
import { toast } from './sheet'

/** Whether something on this phone turns speech into text. */
export const canDictate = (): boolean => speech.isRecognitionAvailable()

/** Nothing went wrong: nobody spoke, or it was ended. */
const QUIET = new Set<ExpoSpeechRecognitionErrorCode>(['aborted', 'no-speech', 'speech-timeout', 'interrupted'])

function trouble(code: ExpoSpeechRecognitionErrorCode): string {
  switch (code) {
    case 'not-allowed':
      return tr('Allow the microphone in the system settings first.', '请先在系统设置里允许使用麦克风。')
    case 'language-not-supported':
      return tr('The phone can’t recognize this language.', '这台手机识别不了这种语言，可以在「设置 > 语音」里换。')
    case 'network':
      return tr('Speech recognition needs a network here.', '这台手机的语音识别要联网，现在连不上。')
    default:
      return tr('Speech recognition did not work.', '语音识别没有成功。')
  }
}

/** Writes what is said behind what is written already. */
export function useDictation(text: string, onText: (text: string) => void) {
  const [listening, setListening] = useState(false)
  // Every page that is open hears of it, and only one of them listens.
  const mine = useRef(false)
  const before = useRef('')

  const join = (words: string): string => {
    const gap = !before.current || /[\s\p{Script=Han}，。！？]$/u.test(before.current) ? '' : ' '
    return words ? before.current + gap + words : before.current
  }
  const ended = (): void => {
    mine.current = false
    setListening(false)
  }
  useSpeechRecognitionEvent('result', ({ isFinal, results }) => {
    if (mine.current) {
      const written = join(results[0]?.transcript.trim() ?? '')
      onText(written)
      if (isFinal) {
        before.current = written
      }
    }
  })
  useSpeechRecognitionEvent('error', ({ error }) => {
    if (mine.current && !QUIET.has(error)) {
      toast(trouble(error))
    }
  })
  useSpeechRecognitionEvent('end', () => mine.current && ended())
  useEffect(() => () => void (mine.current && speech.abort()), [])

  return {
    listening,
    async start(): Promise<void> {
      const { granted } = await speech.requestPermissionsAsync()
      if (!granted) {
        return toast(trouble('not-allowed'))
      }
      before.current = text
      mine.current = true
      setListening(true)
      speech.start({
        lang: getSettings().speech || (getLocales()[0]?.languageTag ?? 'en-US'),
        interimResults: true,
        addsPunctuation: true,
        // Before Android 13 it ends at the first pause.
        continuous: Platform.OS === 'ios' || Number(Platform.Version) >= 33
      })
    },
    stop: () => speech.stop()
  }
}
