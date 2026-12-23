import { useState } from 'react'
import { X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useTranslate } from '@/i18n/use-translate'
import { useMobileEmulatorTabIntroActions } from './use-mobile-emulator-tab-intro-actions'
import { CREATE_ROW_MOBILE_EMULATOR_ID } from '../../tab-bar/create-menu/tab-bar-create-row-item'
import { useIntroArrow, type IntroArrowAnchor } from './use-intro-arrow'

export function MobileEmulatorTabIntroCallout({
  anchor
}: {
  anchor: IntroArrowAnchor
}): React.JSX.Element {
  const t = useTranslate()
  const [callout, setCallout] = useState<HTMLDivElement | null>(null)
  useIntroArrow(callout, anchor, CREATE_ROW_MOBILE_EMULATOR_ID)
  const { keepIntro, hideIntro, dismissIntro } = useMobileEmulatorTabIntroActions()

  return (
    <div
      ref={setCallout}
      className="mobile-emulator-tab-intro-callout--menu mt-1 flex flex-wrap items-center gap-2 rounded-lg bg-muted px-2 py-1.5"
      // Prevent Radix outside-selection so Keep/Hide/Dismiss actions leave the callout’s menu open.
      onPointerDown={(event) => event.preventDefault()}
    >
      <p className="min-w-0 flex-auto basis-32 text-xs leading-4 text-foreground/85">
        {t(
          'auto.components.emulator.pane.MobileEmulatorTabIntroCallout.5789936d9a',
          'Preview iOS simulators while agents drive the screen.'
        )}
      </p>
      <div className="ml-auto flex shrink-0 items-center gap-1">
        <Button type="button" size="xs" variant="secondary" onClick={keepIntro}>
          {t('auto.components.emulator.pane.MobileEmulatorTabIntroCallout.8014b4b80b', 'Keep')}
        </Button>
        <Button type="button" size="xs" variant="ghost-muted" onClick={hideIntro}>
          {t('auto.components.emulator.pane.MobileEmulatorTabIntroCallout.6e051a40b7', 'Hide')}
        </Button>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              type="button"
              variant="ghost-muted"
              size="icon-xs"
              aria-label={t(
                'auto.components.emulator.pane.MobileEmulatorTabIntroCallout.1924982130',
                'Dismiss'
              )}
              onClick={dismissIntro}
            >
              <X className="size-3" />
            </Button>
          </TooltipTrigger>
          <TooltipContent side="top" sideOffset={4}>
            {t('auto.components.emulator.pane.MobileEmulatorTabIntroCallout.1924982130', 'Dismiss')}
          </TooltipContent>
        </Tooltip>
      </div>
    </div>
  )
}
