import Svg, { Path } from 'react-native-svg'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'

type Props = {
  size?: number
  color?: string
}

export function OrcaLogo({ size = 24, color: colorProp }: Props) {
  const colors = useMobileColors()
  const color = colorProp ?? colors.textPrimary
  return (
    <Svg width={size} height={size} viewBox="183 172 658 658">
      <Path
        fill={color}
        transform="matrix(0.757 -0.6534 0.6534 0.757 219 770)"
        d="M0 -17 L129 -54 Q224 -184 494 -121 Q611 -96 767 -12 Q440 -127.5 4 22Z M138 18 Q412 -27 762 25 Q655 74 555 89 L392 33 L448 104 Q321 125 239 111Z"
      />
    </Svg>
  )
}
