import { defineComponent, useIsStreaming } from '@openuidev/react-lang'
import { useId, useState } from 'react'
import { z } from 'zod/v4'
import { keyedEntries } from './openui-entries'
import { useTranslate } from '@/i18n/use-translate'

function chartProps() {
  return z
    .strictObject({
      title: z.string().refine((value) => value.trim().length > 0),
      labels: z.array(z.string()).max(200),
      values: z.array(z.number().finite()).max(200)
    })
    .refine(({ labels, values }) => labels.length === values.length)
}

type Series = z.infer<ReturnType<typeof chartProps>>

function Plot({ labels, values, bars }: Series & { bars: boolean }) {
  const low = Math.min(...values)
  const high = Math.max(...values)
  const min = bars ? Math.min(0, low) : low
  const max = bars ? Math.max(0, high) : high
  // Opposite finite extremes can have an infinite span. Halve only in that case.
  const scale = Number.isFinite(max - min) ? 1 : 2
  const span = max / scale - min / scale
  const y = (value: number) => (span === 0 ? 60 : 8 + ((max / scale - value / scale) / span) * 104)
  const pitch = 304 / values.length
  const x = (index: number) =>
    bars || values.length === 1
      ? 8 + (index + 0.5) * pitch
      : 8 + (index * 304) / (values.length - 1)
  const width = Math.min(54, pitch * 0.72)
  const baseline = min <= 0 && max >= 0 ? y(0) : null
  const ticks = min === max ? [min] : [max, min]
  if (min < 0 && max > 0 && baseline !== null && baseline > 25 && baseline < 95) {
    ticks.push(0)
  }

  return (
    <div
      className="grid min-w-0 grid-cols-[minmax(0,auto)_minmax(0,1fr)] gap-x-1 text-2xs text-muted-foreground tabular-nums"
      aria-hidden="true"
    >
      <div className="relative h-32 max-w-20">
        {ticks.map((tick) => (
          <div key={tick} className="truncate text-right opacity-0">
            {tick}
          </div>
        ))}
        {ticks.map((tick) => (
          <div
            key={tick}
            className="absolute right-0 max-w-full -translate-y-1/2 truncate"
            style={{ top: `${(y(tick) / 120) * 100}%` }}
            title={String(tick)}
          >
            {tick}
          </div>
        ))}
      </div>
      <svg
        viewBox="0 0 320 120"
        preserveAspectRatio="none"
        className="h-32 w-full overflow-visible text-chart-3 dark:text-chart-1"
      >
        {span > 0 &&
          [8, 60, 112].map((height) => (
            <line
              key={height}
              x1={0}
              x2={320}
              y1={height}
              y2={height}
              stroke="var(--border)"
              strokeDasharray="3 4"
            />
          ))}
        {baseline !== null && (
          <line
            x1={0}
            x2={320}
            y1={baseline}
            y2={baseline}
            stroke="var(--muted-foreground)"
            strokeOpacity="0.65"
          />
        )}
        {bars && baseline !== null ? (
          values.map((value, index) => (
            <rect
              key={index}
              x={x(index) - width / 2}
              y={Math.min(y(value), baseline)}
              width={width}
              height={Math.abs(y(value) - baseline)}
              rx={Math.min(3, width / 5)}
              fill="currentColor"
              fillOpacity="0.85"
            >
              <title>{`${labels[index]} · ${value}`}</title>
            </rect>
          ))
        ) : (
          <>
            <polyline
              points={values.map((value, index) => `${x(index)},${y(value)}`).join(' ')}
              fill="none"
              stroke="currentColor"
              strokeWidth={2}
              strokeLinejoin="round"
              vectorEffect="non-scaling-stroke"
            />
            {values.map((value, index) => (
              <circle
                key={index}
                cx={x(index)}
                cy={y(value)}
                r={values.length > 36 ? 1 : 3.5}
                fill="currentColor"
                stroke={values.length > 36 ? 'none' : 'var(--card)'}
              >
                <title>{`${labels[index]} · ${value}`}</title>
              </circle>
            ))}
          </>
        )}
      </svg>
      <div className="relative col-start-2 h-5 min-w-0">
        {labels.map((label, index) => {
          if (labels.length > 5 && index !== 0 && index !== labels.length - 1) {
            return null
          }
          const edge = labels.length > 5 || (!bars && labels.length > 1)
          const shift = edge && index === 0 ? 0 : edge && index === labels.length - 1 ? -100 : -50
          return (
            <span
              key={index}
              title={label}
              className="absolute truncate"
              style={{
                left: `${(x(index) / 320) * 100}%`,
                transform: `translateX(${shift}%)`,
                maxWidth: `${90 / (labels.length > 5 ? 2 : labels.length)}%`
              }}
            >
              {label}
            </span>
          )
        })}
      </div>
    </div>
  )
}

function Chart({ series, bars }: { series: Series; bars: boolean }) {
  const t = useTranslate()
  const streaming = useIsStreaming()
  const [expanded, setExpanded] = useState(false)
  const tableId = useId()
  const { title, labels, values } = series
  if (!Array.isArray(labels) || !Array.isArray(values) || labels.length !== values.length) {
    return null
  }
  return (
    <figure className="m-0 flex min-w-0 flex-col gap-2 rounded-lg border border-border/60 bg-card/40 p-3">
      <figcaption className="flex flex-wrap items-center justify-between gap-1">
        <span className="font-medium text-chat-foreground-strong">{title}</span>
        {values.length > 0 && (
          <span className="text-xs text-muted-foreground tabular-nums">
            {t('components.settings.nativeChat.openUiChartMin', 'Min')} {Math.min(...values)} ·{' '}
            {t('components.settings.nativeChat.openUiChartMax', 'Max')} {Math.max(...values)}
          </span>
        )}
      </figcaption>
      {values.length === 0 ? (
        <span className="text-xs text-muted-foreground">
          {t('components.settings.nativeChat.openUiNoData', 'No data')}
        </span>
      ) : (
        <>
          <Plot {...series} bars={bars} />
          <button
            type="button"
            disabled={streaming}
            aria-expanded={expanded}
            aria-controls={tableId}
            onClick={() => setExpanded(!expanded)}
            className="self-start rounded text-xs text-muted-foreground hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
          >
            {t('components.settings.nativeChat.openUiChartData', 'View data')}
          </button>
          <div id={tableId} hidden={!expanded} className="max-h-56 scrollbar-sleek overflow-auto">
            {expanded && (
              <table aria-label={title} className="w-full! text-left tabular-nums">
                <thead>
                  <tr>
                    <th scope="col">
                      {t('components.settings.nativeChat.openUiChartLabel', 'Label')}
                    </th>
                    <th scope="col">
                      {t('components.settings.nativeChat.openUiChartValue', 'Value')}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {keyedEntries(labels).map(({ key, index, value: label }) => (
                    <tr key={key}>
                      <td>{label}</td>
                      <td>{values[index]}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </>
      )}
    </figure>
  )
}

export const LineChart = defineComponent({
  name: 'LineChart',
  description: 'A line through a single series of labeled values.',
  props: chartProps(),
  component: ({ props }) => <Chart series={props} bars={false} />
})

export const BarChart = defineComponent({
  name: 'BarChart',
  description: 'A single series of labeled bars with a zero baseline.',
  props: chartProps(),
  component: ({ props }) => <Chart series={props} bars />
})
