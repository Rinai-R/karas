import { app } from 'electron'
import classicIcon from '../../../../resources/icon.png?asset'
import classicDevIcon from '../../../../resources/icon-dev.png?asset'
import classicDevMacIcon from '../../../../resources/icon-dev-mac.png?asset'
import watercolorIcon from '../../../../resources/app-icons/orca-watercolor.png?asset'
import watercolorMacIcon from '../../../../resources/app-icons/orca-watercolor-mac.png?asset'
import watercolorMacDockIcon from '../../../../resources/app-icons/orca-watercolor-mac.png?asset&asarUnpack'
import whiteIcon from '../../../../resources/app-icons/orca-white.png?asset'
import whiteMacIcon from '../../../../resources/app-icons/orca-white-mac.png?asset'
import sunsetIcon from '../../../../resources/app-icons/orca-sunset.png?asset'
import sunsetMacIcon from '../../../../resources/app-icons/orca-sunset-mac.png?asset'
import whiteMacDockIcon from '../../../../resources/app-icons/orca-white-mac.png?asset&asarUnpack'
import sunsetMacDockIcon from '../../../../resources/app-icons/orca-sunset-mac.png?asset&asarUnpack'
import type { BuiltInAppIconId } from '../../../shared/app-lifecycle/identity/app-icon'

const isMac = process.platform === 'darwin'

// The -mac variants sit in Apple's 824/1024 icon tile; Windows and Linux keep their larger tiles (#5357).
export const APP_ICON_PATHS = {
  classic: app.isPackaged ? classicIcon : isMac ? classicDevMacIcon : classicDevIcon,
  watercolor: isMac ? watercolorMacIcon : watercolorIcon,
  white: isMac ? whiteMacIcon : whiteIcon,
  sunset: isMac ? sunsetMacIcon : sunsetIcon
} satisfies Record<BuiltInAppIconId, string>

export const MAC_DOCK_ICON_PATHS = {
  watercolor: watercolorMacDockIcon,
  white: whiteMacDockIcon,
  sunset: sunsetMacDockIcon
} satisfies Record<Exclude<BuiltInAppIconId, 'classic'>, string>
