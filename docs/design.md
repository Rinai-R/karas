# Designing the interface

## When this applies

For a new view, a change of layout, a set of icons, or motion. A fix, or a small change that follows what is already there, doesn't need it.

A layout changes because the owner or an issue asked for it, not because a change nearby made it easy.

## How a design is chosen

1. **One brief.** A page with what is wanted, in the words of who asked, screenshots and sizes of how it is now, how similar apps do it, and every state it has to show. It names no solution and no preference. What designers start from can be clicked and has the motion that is there now, which a still picture doesn't show.
2. **Cross design.** At least three designs, each by someone else or by another model. None of them sees the others. All use the same demo data, at actual size, in dark, light and frosted, and in a narrow window.
3. **Cross review.** The designs lose their names, and each designer reviews those of the others. A review names faults and where they are. It gives no scores. Each design is then revised once. One is dropped only if it doesn't work or breaks a rule below, and the reason is written down.
4. **The owner picks**, on one page that has them side by side, unnamed, and can be clicked. Reviews don't decide it: reviewers tend to agree on what is average.
5. **The real thing is compared** with the design that was picked. The owner sees screenshots of the running app before it is merged.
6. **The choice is recorded** at the end of this page, with why the others weren't taken. What it teaches becomes a rule.

## Rules

**Look**

- Look at what is there first. Use the same component at the same size before drawing a new one.
- An icon has no colored tile behind it. Leave it out if the words beside it say the same.
- A button has no fill until the pointer is over it. Otherwise it looks selected.
- Code, commands, times and paths use the font chosen in the settings. No font is written into a view.

**Place**

- What can be done with something is next to it, not at the far edge of a wide window.
- What comes up for a selection comes up where the pointer let go, always by the same rule, and never covers what it is about.
- Words that a user wrote on something stay visible beside it.

**Answer**

- Every action shows what became of it, also when it failed. A failure stays until it is closed, or until the same thing works.
- An offer to undo goes away by itself within seconds and can be closed at once.
- A button does what it says, at once. If it needs a sentence of explanation, change what it does.
- Selecting text never touches the clipboard.

## Decisions

| What | Picked | Not taken |
|---|---|---|
| Bar beside a selection | Note, quote and side chat, at the pointer | The place that hides the least text: it was somewhere else each time |
| Notes on a picture | Written at the mark | In a list at the side: it makes the picture smaller |
| Notes on a reply | Written below the part they are on | Above the composer: one reads them away from what they are about |
| Marks on a page, on the phone | Tap an element or draw, with nothing to choose first | A bar of eight tools |
| Message of a trigger | A card with its name, what to do and what came in | A folded line, and a lightning icon on a tile |
| Chats in the sidebar | One list | Headings by project |
| Workspaces in the sidebar | Names that wrap | The three other designs: the owner asked for this one |
| New session | One list in which the last choice is marked, so that Enter repeats it. Computers are names as those of the workspaces, and one that can't be used says what it needs in place of the list | A form of boxes with a label over each: everything weighed the same. A line under the picked computer: a second look for what the sidebar has already |
| Remote control | Rows that stand apart by room alone, removing in sight only under the pointer and asked for once more in its place, and a page of its own for each way to pair | Cards with a line between rows and a filled button in each: the page was all frames and buttons |
