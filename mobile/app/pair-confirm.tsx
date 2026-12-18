import { useLocalSearchParams, useRouter } from 'expo-router'
import { useMobileTranslation } from '../src/i18n/use-mobile-translation'
import { PairConfirmation } from '../src/pairing/PairConfirmation'
import { pairConfirmServerName } from '../src/pairing/pair-confirm-server-name'
import { resolvePairConfirmRouteState } from '../src/pairing/pair-confirm-state'

export default function PairConfirmScreen() {
  const t = useMobileTranslation()
  const router = useRouter()
  const params = useLocalSearchParams<{ code?: string | string[] }>()
  const code = typeof params.code === 'string' ? params.code : undefined
  return (
    <PairConfirmation
      key={code}
      serverName={pairConfirmServerName(code)}
      routeState={resolvePairConfirmRouteState(params.code, t)}
      onCancel={() => router.replace('/')}
    />
  )
}
