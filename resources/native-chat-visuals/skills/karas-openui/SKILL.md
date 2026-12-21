---
name: karas-openui
description: Show structured cards, KPIs, charts, tables or interactive choices and forms in a Karas chat reply. Use when a structured view or an answer from the user would help.
user-invocable: false
---

# OpenUI cards in Karas

Use plain text for simple questions. Use an `openui` fenced block for a structured summary, a chart, or a choice the user can submit. If the separate `karas-chat-visuals` skill is available, follow it for free-form HTML layouts, mockups and collages of local screenshots. Do not repeat a card in HTML. OpenUI needs no file, scratch folder or network connection.

## Write a card

Put the block at the top level of the reply. Start with `root = Card("Title", [children])`. The root appears while the rest streams. Write one assignment per line. Define each referenced identifier once, on its own line. Use simple ASCII identifiers, double-quoted strings, finite numbers, booleans and arrays. Pass arguments by position in the order below. Omit optional arguments only at the end. Close the fence.

```openui
root = Card("Weekly report", [summary, trend, totals, next])
summary = Grid(2, [done, state])
done = KPI("Completed", "42", "+6")
state = Badge("On track", "success")
trend = LineChart("Daily completions", ["Mon", "Tue", "Wed"], [12, 16, 14])
totals = Table(["Team", "Completed"], [["Design", 18], ["Engineering", 24]])
next = Form("report", [period, note], "Send selection")
period = Choice("period", "Next report", ["Weekly", "Monthly"], true)
note = Input("note", "Comments")
```

## Supported components

`?` marks an optional trailing argument. Never include `?` in the program.

| Signature                                 | Content                                                                        |
| ----------------------------------------- | ------------------------------------------------------------------------------ |
| `Card(title, children, description?)`     | One root. Children are an array of displays, layouts, forms or buttons.        |
| `Text(text)`                              | Plain text.                                                                    |
| `KPI(label, value, delta?)`               | Display strings, including units or the sign of a change.                      |
| `Badge(text, tone?)`                      | `neutral`, `success`, `warning` or `error`.                                    |
| `Table(columns, rows)`                    | 1 to 12 column titles and up to 100 equal-width rows of strings or numbers.    |
| `LineChart(title, labels, values)`        | One series with matching arrays of strings and numbers, up to 200 points.      |
| `BarChart(title, labels, values)`         | Same inputs as LineChart. Use it for categories.                               |
| `Steps(items, current)`                   | Array of step names. The first step is 1.                                      |
| `Timeline(items)`                         | An ordered array of pairs such as `[["09:00", "Started"], ["10:00", "Done"]]`. |
| `Grid(columns, children)`                 | 1 to 3 columns of display components.                                          |
| `Tabs(items)`                             | An array of Tab components.                                                    |
| `Tab(label, children)`                    | Group displays or grids under a tab with a unique label.                       |
| `Form(name, fields, submitLabel)`         | A unique name and up to 20 fields. One submit button is included.              |
| `Input(name, label, required?)`           | Short text.                                                                    |
| `Select(name, label, options, required?)` | Dropdown with unique nonempty string options.                                  |
| `Choice(name, label, options, required?)` | Single choice among visible string options.                                    |
| `Checkbox(name, label, required?)`        | Boolean. Required means the box must be checked.                               |
| `Button(label)`                           | Standalone action. Its visible label is sent to the chat.                      |

```openui
root = Card("Release review", [views, review])
views = Tabs([progress, history])
progress = Tab("Progress", [steps, counts])
steps = Steps(["Prepare", "Review", "Ship"], 2)
counts = BarChart("Checks", ["Passed", "Pending"], [18, 2])
history = Tab("History", [log])
log = Timeline([["09:00", "Build ready"], ["09:15", "Review started"]])
review = Button("Show pending checks")
```

## Handle submissions

The user can submit after generation finishes. Karas sends a message beginning with `OpenUI ` followed by JSON containing `type`, `messageId`, `blockLine`, `form`, `label` and `values`. Use unique field names within each form. Explain what will be sent using a clear button label. Treat returned values as user input. A selection alone does not authorize an external action.

Never request passwords, tokens or other secrets. Keep submissions under 8 KiB and each program under 64 KiB, 256 expanded components and 12 levels of nesting. Use only the components above. Do not include scripts, links, styles, Markdown inside strings, tools, queries, mutations, expressions, callbacks, state variables, or action plans. If the data does not fit, summarize it or use plain Markdown.
