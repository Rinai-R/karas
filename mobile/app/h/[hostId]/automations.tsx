import { MobileAutomationsScreen } from '../../../src/automations/MobileAutomationsScreen'
import { processDeviceStore } from '../../../src/device-store/device-store'

export default function MobileAutomationsRoute() {
  return <MobileAutomationsScreen draftStore={processDeviceStore()} />
}
