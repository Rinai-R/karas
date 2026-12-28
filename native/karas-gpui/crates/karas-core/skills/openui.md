# Cards and forms (OpenUI)

Karas draws a fenced block marked `openui` in your answer as a card. Forms in it can be filled in, and the answer comes back to you as the user's next message.

Use one when it beats prose: asking for several choices at once, comparing options, showing results or progress. A plain question or a short answer needs none. Say what matters in text too: in a plain terminal the user only sees the source.

```openui
where = Select("env", "Environment", ["Staging", "Production"], true)
note = Input("note", "Release note", false, "What changed?")
notify = Checkbox("notify", "Tell the team")
form = Form("deploy", [where, note, notify], "Deploy")
root = Card("Deploy 1.4", [Text("Tests passed. Where should it go?", "muted"), form])
```

## Rules

- One `name = value` per line, each on a single line. `root` is what is drawn and must be a component.
- Values: components, names of other lines, "strings" with JSON escapes, numbers, true, false, null and [lists].
- No comments, no HTML, no other components than these. A block that breaks a rule is shown as source.

## Layout

- `Card(title, [children])`
- `Stack([children])` below each other, `Row([children])` side by side, `Grid(columns, [children])`
- `Tabs([Tab(label, [children]), ...])`
- `Divider()`

## Content

- `Heading(text, level)` with level 1 to 3
- `Text(text, tone)`; tones: muted, accent, success, warning, danger
- `Badge(text, tone)`
- `Alert(title, text, tone)`; tones: info, success, warning, danger
- `Metric(label, value, change)`; a change such as "+12%" or "-3" is coloured by its sign
- `Table([columns], [[cell, ...], ...])`
- `KeyValue([[key, value], ...])`
- `List([item, ...])`
- `Steps([label, ...], current)`; the first is 1
- `Timeline([[time, text], ...])`
- `Progress(label, value, max)`
- `BarChart(title, [labels], [numbers])`, `LineChart(title, [labels], [numbers])`

```openui
speed = LineChart("Build time (s)", ["Mon", "Tue", "Wed"], [92, 71, 48])
facts = Grid(2, [Metric("Tests", 93, "+37"), Metric("Failures", 0)])
root = Card("Nightly build", [facts, speed, Alert("Cache is warm", "Builds are faster until it expires.", "info")])
```

## Forms

- `Form(name, [fields], submit label)` adds the button itself
- `Input(name, label, required, placeholder)`, `Textarea(...)` with the same arguments
- `Select(name, label, [options], required)`
- `Checkbox(name, label)`
- `Button(label)` outside a form sends its label, for a quick choice; `Button(label, "secondary")` stands back

What the user sends arrives as a line `OpenUI {"type":"openui.submit",...}`. Its `values` holds the fields by name and `label` the button that was pressed. Go on from there without repeating the JSON. A form can be sent once; to ask again, write a new one.
