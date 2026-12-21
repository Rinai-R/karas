import { createLibrary, defineComponent, useIsStreaming } from '@openuidev/react-lang'
import { z } from 'zod/v4'
import { keyedEntries } from './openui-entries'
import { Badge as UiBadge } from '@/components/ui/badge'
import { Tabs as UiTabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { cn } from '@/lib/class-names'
import { BarChart, LineChart } from './openui-charts'
import { Button, Form, formFields, MAX_FORM_FIELDS } from './openui-form'

const label = z.string().refine((value) => value.trim().length > 0)

const Text = defineComponent({
  name: 'Text',
  description: 'Plain text.',
  props: z.strictObject({ text: z.string() }),
  component: ({ props }) => <div className="min-w-0 whitespace-pre-wrap">{props.text}</div>
})

const KPI = defineComponent({
  name: 'KPI',
  description: 'A labeled value with an optional change.',
  props: z.strictObject({ label, value: z.string(), delta: z.string().optional() }),
  component: ({ props }) => (
    <div className="min-w-0 rounded-lg border border-border/60 bg-card/40 p-3">
      <div className="text-xs text-muted-foreground">{props.label}</div>
      <div className="mt-1 flex flex-wrap items-baseline gap-x-2 tabular-nums">
        <span className="text-xl font-semibold text-chat-foreground-strong">{props.value}</span>
        {props.delta && <span className="text-xs text-muted-foreground">{props.delta}</span>}
      </div>
    </div>
  )
})

const badgeVariants = {
  neutral: 'secondary',
  success: 'success',
  warning: 'warning',
  error: 'destructive'
} as const

const Badge = defineComponent({
  name: 'Badge',
  description: 'A short status label.',
  props: z.strictObject({
    text: label,
    tone: z.enum(['neutral', 'success', 'warning', 'error']).optional()
  }),
  component: ({ props }) => (
    <UiBadge
      variant={badgeVariants[props.tone ?? 'neutral']}
      className="max-w-full self-start whitespace-normal"
    >
      {props.text}
    </UiBadge>
  )
})

const Table = defineComponent({
  name: 'Table',
  description: 'A table with one cell in each row for every column title.',
  props: z
    .strictObject({
      columns: z.array(label).min(1).max(12),
      rows: z.array(z.array(z.union([z.string(), z.number()])).max(12)).max(100)
    })
    .refine(({ columns, rows }) => rows.every((row) => row.length === columns.length)),
  component: ({ props: { columns, rows } }) => (
    <div className="max-h-80 min-w-0 scrollbar-sleek overflow-auto rounded-lg border border-border/60">
      <table className="m-0! w-full! text-left text-xs tabular-nums">
        <thead className="sticky top-0 bg-card text-chat-foreground-strong">
          <tr>
            {keyedEntries(columns).map(({ value: column, key }) => (
              <th key={key} scope="col" className="min-w-20 px-3 py-2 font-medium">
                {column}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {keyedEntries(rows).map(({ value: row, key }) => (
            <tr key={key} className="border-t border-border/60">
              {row?.map((cell, column) => (
                <td key={column} className="px-3 py-2">
                  {cell}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
})

const Steps = defineComponent({
  name: 'Steps',
  description: 'An ordered list with a one-based current step.',
  props: z
    .strictObject({ items: z.array(label).min(1), current: z.int().positive() })
    .refine(({ items, current }) => current <= items.length),
  component: ({ props: { items, current } }) => (
    <ol className="m-0! flex min-w-0 list-none! flex-wrap gap-3 p-0!">
      {keyedEntries(items).map(({ value: item, key, index }) => (
        <li
          key={key}
          aria-current={index + 1 === current ? 'step' : undefined}
          className="m-0! flex min-w-0 items-center gap-2 text-muted-foreground aria-[current=step]:font-medium aria-[current=step]:text-chat-foreground-strong"
        >
          <span
            aria-hidden="true"
            className={cn(
              'grid size-5 shrink-0 place-items-center rounded-full bg-muted text-xs tabular-nums',
              index + 1 < current && 'bg-status-success-background text-status-success',
              index + 1 === current && 'bg-primary text-primary-foreground'
            )}
          >
            {index + 1}
          </span>
          {item}
        </li>
      ))}
    </ol>
  )
})

const Timeline = defineComponent({
  name: 'Timeline',
  description: 'An ordered list of time and event pairs.',
  props: z.strictObject({ items: z.array(z.tuple([z.string(), z.string()])) }),
  component: ({ props }) => (
    <ol className="m-0! grid min-w-0 list-none! grid-cols-[fit-content(35%)_1fr] gap-x-3 gap-y-2 p-0!">
      {keyedEntries(props.items).map(({ value: item, key }) => (
        <li key={key} className="contents">
          <span className="text-muted-foreground tabular-nums">{item?.[0]}</span>
          <span className="border-l-2 border-border pl-3">{item?.[1]}</span>
        </li>
      ))}
    </ol>
  )
})

const displays = [Text, KPI, Badge, Table, LineChart, BarChart, Steps, Timeline] as const
const displayRefs = displays.map((display) => display.ref)

const Grid = defineComponent({
  name: 'Grid',
  description: 'One to three columns of displays.',
  props: z.strictObject({
    columns: z.int().min(1).max(3),
    children: z.array(z.union(displayRefs))
  }),
  component: ({ props, renderNode }) => (
    <div
      className={cn(
        'grid min-w-0 grid-cols-1 gap-2',
        props.columns === 2 && '@xs:grid-cols-2',
        props.columns === 3 && '@xs:grid-cols-2 @md:grid-cols-3'
      )}
    >
      {renderNode(props.children)}
    </div>
  )
})

const Tab = defineComponent({
  name: 'Tab',
  description: 'A named panel containing displays or grids.',
  props: z.strictObject({ label, children: z.array(z.union([...displayRefs, Grid.ref])) }),
  component: ({ props, renderNode }) => (
    <div className="flex min-w-0 flex-col gap-3">{renderNode(props.children)}</div>
  )
})

const Tabs = defineComponent({
  name: 'Tabs',
  description: 'Switch between uniquely labeled panels.',
  props: z.strictObject({ items: z.array(Tab.ref).min(1) }),
  component: function TabsView({ props: { items }, renderNode }) {
    const streaming = useIsStreaming()
    if (!items.length) {
      return null
    }
    // Keep Radix IDs stable and free of whitespace while a label is streaming.
    return (
      <UiTabs defaultValue="0" className="min-w-0">
        <TabsList className="max-w-full justify-start overflow-x-auto">
          {keyedEntries(items, (tab) => tab?.props.label).map(({ value: item, key, index }) => (
            <TabsTrigger key={key} value={String(index)} disabled={streaming} className="flex-none">
              {item?.props.label}
            </TabsTrigger>
          ))}
        </TabsList>
        {keyedEntries(items, (tab) => tab?.props.label).map(({ value: item, key, index }) => (
          <TabsContent key={key} value={String(index)} className="min-w-0">
            {renderNode(item)}
          </TabsContent>
        ))}
      </UiTabs>
    )
  }
})

const Card = defineComponent({
  name: 'Card',
  description: 'The root card, containing displays, layouts and actions.',
  props: z.strictObject({
    title: label,
    children: z.array(z.union([...displayRefs, Grid.ref, Tabs.ref, Form.ref, Button.ref])),
    description: z.string().optional()
  }),
  component: ({ props, renderNode }) => (
    <section className="@container flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-chat-sheet p-3 text-sm leading-relaxed wrap-anywhere">
      <header>
        <div
          role="heading"
          aria-level={3}
          className="text-sm font-semibold text-chat-foreground-strong"
        >
          {props.title}
        </div>
        {props.description && <div className="mt-1 text-muted-foreground">{props.description}</div>}
      </header>
      {renderNode(props.children)}
    </section>
  )
})

export const openUiLibrary = createLibrary({
  root: Card.name,
  components: [Card, ...displays, Grid, Tabs, Tab, Form, ...formFields, Button]
})

// A react-lang .ref describes a component's props for JSON Schema. The parser returns
// { typeName, props, ... } instead, and accepts any component in a reference slot.
// Validate that envelope at each level, including panels that Radix has not mounted.
function element<P extends z.ZodType>(name: string, props: P) {
  return z.object({
    type: z.literal('element'),
    typeName: z.literal(name),
    partial: z.literal(false),
    props
  })
}

const displayElements = displays.map(({ name, props }) => element(name, props))
const grid = element(Grid.name, Grid.props.extend({ children: z.array(z.union(displayElements)) }))
const tab = element(
  Tab.name,
  Tab.props.extend({
    children: z.array(z.discriminatedUnion('typeName', [grid, ...displayElements]))
  })
)
const tabs = element(
  Tabs.name,
  Tabs.props.extend({
    items: z
      .array(tab)
      .min(1)
      .refine((items) => new Set(items.map((item) => item.props.label)).size === items.length)
  })
)
const form = element(
  Form.name,
  Form.props.extend({
    fields: z
      .array(z.union(formFields.map(({ name, props }) => element(name, props))))
      .max(MAX_FORM_FIELDS)
      .refine((fields) => new Set(fields.map((field) => field.props.name)).size === fields.length)
  })
)
const card = element(
  Card.name,
  Card.props.extend({
    children: z.array(
      z.discriminatedUnion('typeName', [
        grid,
        tabs,
        form,
        element(Button.name, Button.props),
        ...displayElements
      ])
    )
  })
)

export function isValidOpenUiRoot(root: unknown): boolean {
  const result = card.safeParse(root)
  if (!result.success) {
    return false
  }
  const forms = new Set<string>()
  for (const { props } of result.data.props.children) {
    if (!('name' in props)) {
      continue
    }
    if (forms.has(props.name)) {
      return false
    }
    forms.add(props.name)
  }
  return true
}
