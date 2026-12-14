# Theme

The colours raul and hugo paint with.

Both interfaces have a theme. The domain does not: a task file never names a
colour, and `crates/core` stays UI-free.

## The slots

A slot names a **role**, not a colour. Two presets can paint the same slot
differently.

| slot | what it paints |
|---|---|
| `chrome.title` | the title line, the product name |
| `chrome.tab_active` | the tab that is showing |
| `chrome.tab_inactive` | the other tabs |
| `chrome.tab_index` | the `3/6` index |
| `chrome.border` | a block's border |
| `chrome.border_focus` | the border of the focused block |
| `chrome.footer` | the filter note's count, `2 of 5 · 3 filtered out`, above the footer |
| `chrome.key` | a key label in the footer and in the help overlay |
| `chrome.surface` | the background of hugo's sidebar: a step darker than the base, so the sidebar is recessed |
| `text.normal` | ordinary text |
| `text.dim` | secondary text: the empty state, a marker, a hint under a line, a separator, a path, a tab that is not built yet |
| `text.strong` | a count, a title that matters |
| `text.selected` | the mark in a document: a search or a marked span, the accent at full opacity |
| `text.selected_bg` | the selected row: a subtle tint under the row, which keeps its own colours |
| `semantic.ok` | a clean result, a finished task |
| `semantic.warn` | something wants attention and is not broken |
| `semantic.error` | a failure: an unreadable file, a failed criterion, an escalation, no coding-crew folder found |
| `semantic.info` | neutral information |
| `semantic.human` | the human lane: approve, review, and the facts that wait on it — "wait on a human" |
| `semantic.agent` | the agent lane: claimable, running |
| `role.orchestrator` | the orchestrator's icon and name, in the crew and the sidebar |
| `role.runner` | the builder's icon and name |
| `role.reviewer` | the reviewer's icon and name |

The planner takes `semantic.human`, the lane its icon is drawn from.

The words that name a lane take the lane's slot: "wait on a human" is
`semantic.human`, and the number beside it is `text.strong`. The same fact
is never painted two ways on one screen.

## The phases and their slots

Eight phases, six slots: five semantic ones and the dim. A phase never names
a colour; it names a slot.

| phase | slot | why |
|---|---|---|
| `draft` | `text.dim` | nothing has been said about it yet |
| `groomed` | `semantic.human` | a human approves it |
| `approved` | `semantic.agent` | an agent can take it |
| `executing` | `semantic.agent` | an agent is on it |
| `code-review` | `semantic.human` | a human reviews it |
| `remediating` | `semantic.warn` | it is being fixed |
| `needs-human` | `semantic.error` | the review budget ran out; a person has to step in |
| `done` | `semantic.ok` | it is finished |

## The reasons and their slots

Three reasons wait on a human, and they take the same slots as the phases
they stand for:

| reason | slot | why |
|---|---|---|
| `approve` | `semantic.human` | a human approves it |
| `review` | `semantic.human` | a human reviews it |
| `escalated` | `semantic.error` | the review budget ran out; a person has to step in |

An escalation is the one reason that is a failure, and it is painted like one.
The count beside a reason is `text.strong`, as every other count is.

## The titles of the blocks

The title of a block is `text.strong`: a title that matters. It sits on the
border, and the border's attributes bleed into it, so the dimming of a dimmed
border is taken away again: a title is never dimmed.

The border of a block is `chrome.border`, and the border of the focused one is
`chrome.border_focus`.

hugo's main pane is the one exception: its block titles and section headings
take the accent, `chrome.tab_active`, the bold the sidebar's group labels use,
so the pane's sections read as the sections of one screen. raul's titles stay
`text.strong`.

## The selection

A selected row is `▌` on `chrome.border_focus`, and the row on
`text.selected_bg`. The row's text keeps its own colours, so a status stays
readable on the selection; the tint carries the selection, the bar marks it.

The mark in a document is the one place the accent is painted whole:
`text.selected` is the accent with the base on it, as a search or a marked
span is.

## The markdown engine

The detail pane draws with the vendored leaf engine. Its `MarkdownTheme` has
47 colour fields and its own four palettes; raul uses none of them. Instead
`Theme::markdown_theme()` paints every field from the **document's own
palette**: twenty-seven roles, which are not the chrome's twenty-three slots. The
roles are recorded in [palettes.md](palettes.md), role by role, with the
value each preset gives them and the figures the tests recompute.

The document's headings are the three levels the projection writes: `#` for a
section, `##` for an item under it, and `###` for a finding under its round.
The engine's `heading_4` and `heading_other` join the deepest, because the
document has no level below `###`. The record's title is a label, not prose,
and is never a heading.

A field takes **one side of one role**: a foreground for a field that paints
a word or a line, a background for a field that paints one. Six of the roles
name a pair, and the side column says which side a field takes. `ENGINE_ROLES`
in the theme crate is the mapping; the test below holds this table and the
code together.

That promise stops at `MarkdownTheme`. The engine paints the **tokens of a
code block** with syntect's own theme. Raul does not reach the engine's
themes. A detail pane with fenced code therefore shows syntect's palette
alongside ours, and the detail-pane unit must either avoid syntax highlighting
or handle syntect's theme deliberately.

The detail pane handles it deliberately: each preset pairs the code tokens
with a syntect theme derived from its own document palette, so the tokens
follow the preset. The mapping is in [palettes.md](palettes.md#the-codes-syntax).
There is no avoiding it: an empty syntax set panics, and a scope-less syntect
theme paints the tokens black.

`MarkdownTheme` carries colours only: no role and no attributes reach it. In
the terminal preset every role resolves to `Color::Reset`, so the engine
names no colour at all, and what still tells one role from another is the
engine's own modifiers — bold on headings and strong text, underlined on
links among them.

**The search is not offered in any preset.** The engine paints a hit's
background and keeps the searched span's own foreground. The document
palette gives a hit a background of its own — the line's grade — but the
current match needs a stronger patch, and the palette's strongest patch is
the accent, which the selection already spends on the mark.

- In the **dark** preset the hit's background is the line's `#3d444d`, and the
  prose on it reads at 6.38:1; the current match is the accent `#79c0ff`, and
  the prose on it reads at 1.26:1.
- In the **nord** preset the hit's background is nord3 `#4c566a`, and the
  prose on it reads at 5.46:1; the current match is nord8 `#88c0d0`, and the
  prose on it reads at 1.48:1.
- In the **catppuccin** preset the hit's background is surface1 `#45475a`,
  and the prose on it reads at 5.15:1; the current match is mauve `#cba6f7`,
  and the prose on it reads at 1.15:1.
- In the **dracula** preset the hit's background is the current line
  `#6272a4`, and the prose on it reads at 4.41:1; the current match is purple
  `#bd93f9`, and the prose on it reads at 2.26:1.
- In the **light** preset the hit's background is the line's `#d0d7de`, and
  the prose on it reads at 8.77:1; the current match is the accent `#0969da`,
  and the prose on it reads at 2.45:1.
- In the **latte** preset the hit's background is the line's `#bcc0cc`, and
  the prose on it reads at 3.44:1; the current match is the accent `#8839ef`,
  and the prose on it reads at 1.15:1.
- In the **alucard** preset the hit's background is the line's `#6c664b`, and
  the prose on it reads at 2.86:1; the current match is the accent `#644ac9`,
  and the prose on it reads at 2.64:1.
- In the **terminal** preset the engine's fields are `Color::Reset`, so the
  engine paints no background at all: the current match is a bold word with
  no box around it, and the other hits are not marked.

The current match reads below 3:1 in every colour preset. Search waits for a
readable pairing; the document's own palette did not give it one, and the
ruling stands.

| field | role | side | why |
|---|---|---|---|
| `search_highlight_bg` | `document.search` | hit | a hit takes the document's hit background; the engine keeps the span's own foreground, so the search is not offered |
| `search_match_bg` | `document.search` | match | the current match takes the stronger background; the same limitation |
| `code_gutter` | `document.list.3` | — | the gutter is quiet: its numbers are words at the quietest grade, and the engine dims them (`Modifier::DIM`) |
| `blockquote_marker` | `document.quote` | — | a quote's bar takes the quote's colour |
| `list_level_1` | `document.list.1` | — | the first list depth is the first step of its own scale |
| `list_level_2` | `document.list.2` | — | the second is a step dimmer |
| `list_level_3` | `document.list.3` | — | the third is a step dimmer again |
| `ordered_list` | `document.list.1` | — | an ordered marker ranks with the first list depth |
| `table_border` | `document.rule` | line | a table's frame is a line |
| `table_separator` | `document.rule` | header | the header rule is part of the header, so it takes the header's grade |
| `table_header` | `document.heading.item` | — | a table header is a chromatic heading, so it reads apart from the prose under it |
| `table_cell` | `document.text` | body | a cell is ordinary prose |
| `heading_1` | `document.heading.section` | — | the `#` line: a section |
| `heading_2` | `document.heading.item` | — | the `##` line: an item under a section |
| `heading_3` | `document.heading.finding` | — | the `###` line: a finding under its round |
| `heading_4` | `document.heading.finding` | — | the document has no level below `###` |
| `heading_other` | `document.heading.finding` | — | h5 and h6 join the deepest level |
| `heading_underline` | `document.rule` | line | an underline is a line |
| `code_frame` | `document.rule` | line | a code block's frame is a line |
| `code_label` | `document.list.3` | — | the language label is a word at the quietest grade, quiet beside the frame |
| `inline_code_fg` | `document.code` | text | inline code is the code's ink |
| `inline_code_bg` | `document.code` | chip | the chip behind the ink |
| `rule` | `document.rule` | line | a rule is a line |
| `link_icon` | `document.link` | — | links are one role |
| `link_text` | `document.link` | — | the text of a link |
| `link_hover` | `document.link` | — | mapped for the 47; the vendored engine never reads it |
| `blockquote_text` | `document.quote` | — | quoted prose takes the quote's colour |
| `text` | `document.text` | body | ordinary prose |
| `strong_text` | `document.text` | emphasis | strong prose is the prose's emphasis |
| `latex_inline_fg` | `document.code` | text | inline maths is the code family's ink |
| `latex_inline_bg` | `document.code` | chip | and its chip |
| `latex_block_fg` | `document.code` | text | block maths is the code family's ink |
| `mermaid_keyword` | `document.code` | text | a diagram keyword is the code family's ink |
| `mermaid_arrow` | `document.rule` | line | an arrow is a line |
| `mermaid_label` | `document.text` | body | a node label is a word |
| `mermaid_block_fg` | `document.code` | text | the diagram's ink |
| `mark_fg` | `document.selection` | foreground | a marked word takes the mark's foreground |
| `mark_bg` | `document.selection` | background | and its background |
| `task_checked` | `document.task` | done | a checked box |
| `task_unchecked` | `document.task` | open | an open box |
| `alert_note` | `document.alert.note` | — | a note is one of the five alerts |
| `alert_tip` | `document.alert.tip` | — | a tip is one of the five |
| `alert_important` | `document.alert.important` | — | importance is one of the five |
| `alert_warning` | `document.alert.warning` | — | a warning is one of the five |
| `alert_caution` | `document.alert.caution` | — | a caution is one of the five |
| `footnote_ref` | `document.link` | — | a footnote's reference ranks with a link |
| `footnote_text` | `document.text` | body | a footnote's note is prose |

The engine's own four markdown palettes — arctic, forest, ocean and
solarized-dark — are never read. A family palette from
[palettes.md](palettes.md) reaches `MarkdownTheme` through the document's own
twenty-seven roles. The eight syntax roles are the code's tokens: the detail pane
pairs each preset with a syntect theme that paints them, so they reach the
engine through that theme and not through `MarkdownTheme`.

## The presets

| preset | what it is |
|---|---|
| `dark` | the default: the dark palette |
| `nord` | the Nord family's palette |
| `catppuccin` | the Catppuccin family's palette, the mocha flavour |
| `dracula` | the Dracula family's palette, the Dracula Classic variant |
| `light` | ours: the light palette, the dark one in light keys |
| `latte` | the Catppuccin family's palette, the latte flavour |
| `alucard` | the Dracula family's palette, the Alucard Classic variant |
| `terminal` | no colours of our own — the terminal's palette is used |

The preset is chosen with a name, on the command line or in the
configuration: `raul --theme dark|nord|catppuccin|dracula|light|latte|alucard|terminal`.
A theme file on disk is chosen the same way, by its own name.

The `dark` preset is ours, hand-tuned, and its values are written down in
[palettes.md](palettes.md), with their roles and their contrast. The `nord`
preset is the Nord family's, and its values are recorded in the same file.
The `catppuccin` preset is the Catppuccin family's mocha flavour, and its
values are recorded there too. The `dracula` preset is the family's Dracula
Classic variant, and its values are recorded there too. The `light` preset is
ours as well, hand-tuned in the light keys, and the `latte` and `alucard`
presets are the families' own light variants; their values are recorded in
[theme.md](theme.md), in the section below.

The colour presets paint the document's twenty-seven roles from the same
family palettes; the roles, their values and their figures are recorded in
[palettes.md](palettes.md) for the dark ones and in the section below for the
light ones. The terminal preset paints every document role `Color::Reset`, the
way it paints no slot's colour.

**The dark, nord, catppuccin and dracula presets assume a terminal with a
dark background, and paint none of their own, except two.** The background is
the terminal's own; every colour of the palettes is picked to read on a dark
one. The two exceptions are `chrome.surface` and `text.selected_bg`, derived a
step from the base; the terminal's own background is the base of every row.

**The light themes are built.** Our `light` preset and the families' own light
variants — Catppuccin Latte and Dracula Alucard — are in the catalogue, with
their values and their derivations in the section below. Nord Light waits: the
family's aurora is a palette for a dark background, and on its own snow storm
it reads between 1.16:1 and 3.03:1, so no palette that holds the floor can be
built from it. The Catppuccin frappé and macchiato flavours wait with it.

**Selection is a tint, and the mark is the accent whole.** A terminal has no
alpha compositing, so a translucent selection is not available: the selected
row is a tint derived from the surface, and a document's mark is the accent
whole. The terminal preset has no tint and no accent: its selection is
reversed video, and its own section below says so.

## The light presets

Three presets are built for the light terminals: ours, `light`, and the
families’ own light variants, `latte` and `alucard`. A light preset is the
dark palette’s mapping in light keys: the roles are the same, the values are
the family’s own, and the greys invert — the family’s darkest foreground
takes the title, the showing tab and the raised text, and the ordinary text
takes the grey below it.

**A light palette derives its two backgrounds with its own shares.** The dark
palettes take a third toward black for the surface and a tenth toward the
accent for the tint. A light palette’s own accents are lighter: a third
toward black would put a mid-grey under them, and they would not read on it.
Each light palette’s shares are derived so that its words read on the
surface and its tint stays a step from it, and each one is recorded below.

**The code’s chip is the surface.** The dark palettes put the code’s ink on
the selected row’s tint. A light palette’s tint is a wash of the accent, and
the family’s accents do not read on it, so the chip is the surface: a step
from the base, under the ink.

### Ours: the light palette

The base is `#ffffff`, the terminal’s own white.

| slot | the role it plays | the value | the figure |
|---|---|---|---|
| `chrome.title` | the darkest foreground | `#0b0e14` | 19.32:1 |
| `chrome.tab_active` | the main foreground | `#2d333b` | 12.74:1 |
| `chrome.tab_inactive` | the second foreground | `#4a5159` | 8.04:1 |
| `chrome.tab_index` | the dimmed foreground | `#6e7681` | 4.59:1 |
| `chrome.border` | the border colour | `#d0d7de` | 1.45:1 |
| `chrome.border_focus` | the accent | `#0969da` | 5.19:1 |
| `chrome.footer` | the dimmed foreground | `#6e7681` | 4.59:1 |
| `chrome.key` | the attention colour | `#6b4800` | 8.23:1 |
| `text.normal` | the main foreground | `#2d333b` | 12.74:1 |
| `text.dim` | the muted foreground | `#5b636b` | 6.10:1 |
| `text.strong` | the raised foreground | `#1f2328` | 15.80:1 |
| `text.selected` | the mark: the accent, at full opacity | `#0969da` | 5.19:1 |
| `semantic.ok` | the success colour | `#1a7f37` | 5.08:1 |
| `semantic.warn` | the warning colour | `#8a6100` | 5.54:1 |
| `semantic.error` | the error colour | `#cf222e` | 5.36:1 |
| `semantic.info` | a neutral foreground | `#5f6368` | 6.05:1 |
| `semantic.human` | the accent | `#0969da` | 5.19:1 |
| `semantic.agent` | the second accent | `#8250df` | 5.05:1 |
| `role.orchestrator` | the attention colour | `#6b4800` | 8.23:1 |
| `role.runner` | a teal of the palette’s own | `#1b7c83` | 4.93:1 |
| `role.reviewer` | a pink of the palette’s own | `#bf3989` | 5.05:1 |
| `chrome.surface` | the base a step toward black — derived | `#ebebeb` | — |
| `text.selected_bg` | the surface a step toward the accent — derived | `#bed1e8` | — |

The surface is the base mixed 8% toward black and the tint the surface mixed 20% toward the accent.

### Catppuccin Latte

The base is `#eff1f5`, the family’s own.

| slot | the role it plays | the value | the figure |
|---|---|---|---|
| `chrome.title` | the family’s darkest foreground | `#4c4f69` | 7.06:1 |
| `chrome.tab_active` | the main foreground | `#4c4f69` | 7.06:1 |
| `chrome.tab_inactive` | the borrowed second foreground | `#7c7f93` | 3.49:1 |
| `chrome.tab_index` | the dimmed chrome | `#9ca0b0` | 2.30:1 |
| `chrome.border` | the border | `#bcc0cc` | 1.61:1 |
| `chrome.border_focus` | the accent | `#8839ef` | 4.79:1 |
| `chrome.footer` | the muted foreground | `#5c5f77` | 5.53:1 |
| `chrome.key` | the attention colour | `#df8e1d` | 2.31:1 |
| `text.normal` | the main foreground | `#4c4f69` | 7.06:1 |
| `text.dim` | the dimmed foreground | `#6c6f85` | 4.37:1 |
| `text.strong` | the raised foreground | `#4c4f69` | 7.06:1 |
| `text.selected` | the mark: the accent, at full opacity | `#8839ef` | 4.79:1 |
| `semantic.ok` | the success colour | `#40a02b` | 2.96:1 |
| `semantic.warn` | the warning colour | `#fe640b` | 2.64:1 |
| `semantic.error` | the error colour | `#d20f39` | 4.80:1 |
| `semantic.info` | the main foreground, the family’s fallback neutral | `#4c4f69` | 7.06:1 |
| `semantic.human` | the accent | `#8839ef` | 4.79:1 |
| `semantic.agent` | the second accent | `#1e66f5` | 4.34:1 |
| `role.orchestrator` | a maroon of the family’s own | `#e64553` | 3.48:1 |
| `role.runner` | the teal | `#179299` | 3.31:1 |
| `role.reviewer` | the lavender | `#7287fd` | 2.81:1 |
| `chrome.surface` | the base a step toward black — derived | `#e5e7eb` | — |
| `text.selected_bg` | the surface a step toward the accent — derived | `#d7cdec` | — |

The surface is the base mixed 4% toward black and the tint the surface mixed 15% toward the accent.

### Dracula Alucard

The base is `#fffbeb`, the family’s own.

| slot | the role it plays | the value | the figure |
|---|---|---|---|
| `chrome.title` | the main foreground | `#1f1f1f` | 15.89:1 |
| `chrome.tab_active` | the main foreground | `#1f1f1f` | 15.89:1 |
| `chrome.tab_inactive` | the borrowed muted foreground | `#6c664b` | 5.56:1 |
| `chrome.tab_index` | the muted foreground | `#6c664b` | 5.56:1 |
| `chrome.border` | the border | `#6c664b` | 5.56:1 |
| `chrome.border_focus` | the accent | `#644ac9` | 6.02:1 |
| `chrome.footer` | the muted foreground | `#6c664b` | 5.56:1 |
| `chrome.key` | the attention colour | `#846e15` | 4.80:1 |
| `text.normal` | the main foreground | `#1f1f1f` | 15.89:1 |
| `text.dim` | the muted foreground | `#6c664b` | 5.56:1 |
| `text.strong` | the raised foreground | `#1f1f1f` | 15.89:1 |
| `text.selected` | the mark: the accent, at full opacity | `#644ac9` | 6.02:1 |
| `semantic.ok` | the success colour | `#14710a` | 5.96:1 |
| `semantic.warn` | the warning colour | `#a34d14` | 5.58:1 |
| `semantic.error` | the error colour | `#cb3a2a` | 4.85:1 |
| `semantic.info` | the main foreground, the family’s fallback neutral | `#1f1f1f` | 15.89:1 |
| `semantic.human` | the accent | `#644ac9` | 6.02:1 |
| `semantic.agent` | the second accent | `#036a96` | 5.78:1 |
| `role.orchestrator` | the family’s one unspent hue | `#a3144d` | 7.33:1 |
| `role.runner` | the agent lane’s hue, reused | `#036a96` | 5.78:1 |
| `role.reviewer` | the attention hue, reused | `#846e15` | 4.80:1 |
| `chrome.surface` | the base a step toward black — derived | `#ebe7d8` | — |
| `text.selected_bg` | the surface a step toward the accent — derived | `#d5ced6` | — |

The surface is the base mixed 8% toward black and the tint the surface mixed 16% toward the accent.

### The slots below the floor

A light family's own accents are lighter than the floor the dark palettes
hold: the Catppuccin latte flavours read below 3:1 on a light base, and a
theme is a palette, not a mood — the values are the family's own. These are
the word slots that fall short of the floor, and the figures they read at.
Every other word of every light preset holds it on the background it sits on.
`light`'s `chrome.footer` is named for the tint alone, where its labels do
not sit: on the base it reads 4.59:1. A border and the `3/6` index are lines,
not words: they may sit below it, and `latte`'s `chrome.tab_index` does, at
2.30:1 on the base ([palettes.md](palettes.md), rules 3 and 4).

| preset | slot | on the base | on the surface | on the tint |
|---|---|---|---|---|
| `light` | `chrome.footer` | 4.59:1 | 3.85:1 | 2.95:1 |
| `latte` | `chrome.key` | 2.31:1 | 2.11:1 | 1.72:1 |
| `latte` | `semantic.ok` | 2.96:1 | 2.70:1 | 2.20:1 |
| `latte` | `semantic.warn` | 2.64:1 | 2.41:1 | 1.96:1 |
| `latte` | `role.orchestrator` | 3.48:1 | 3.18:1 | 2.59:1 |
| `latte` | `role.runner` | 3.31:1 | 3.02:1 | 2.47:1 |
| `latte` | `role.reviewer` | 2.81:1 | 2.57:1 | 2.10:1 |

The document’s roles below the floor, on the base:

| preset | role | side | the figure |
|---|---|---|---|
| `latte` | `document.heading.finding` | — | 2.31:1 |
| `latte` | `document.list.1` | — | 2.96:1 |
| `latte` | `document.quote` | — | 2.81:1 |
| `latte` | `document.alert.tip` | — | 2.96:1 |
| `latte` | `document.alert.warning` | — | 2.64:1 |
| `latte` | `document.task` | done | 2.96:1 |
| `latte` | `document.syntax.string` | — | 2.96:1 |
| `latte` | `document.syntax.type` | — | 2.31:1 |

### The document palette of the light presets

The three light presets paint the document’s twenty-seven roles from their
own families, as the dark ones do.

| role | side | `light` | `latte` | `alucard` |
|---|---|---|---|---|
| `document.heading.section` | — | `#0969da` 5.19:1 | `#8839ef` 4.79:1 | `#644ac9` 6.02:1 |
| `document.heading.item` | — | `#1b7c83` 4.93:1 | `#1e66f5` 4.34:1 | `#036a96` 5.78:1 |
| `document.heading.finding` | — | `#6b4800` 8.23:1 | `#df8e1d` 2.31:1 | `#846e15` 4.80:1 |
| `document.text` | body | `#2d333b` 12.74:1 | `#5c5f77` 5.53:1 | `#1f1f1f` 15.89:1 |
| `document.text` | emphasis | `#1f2328` 15.80:1 | `#4c4f69` 7.06:1 | `#6c664b` 5.56:1 |
| `document.list.1` | — | `#1a7f37` 5.08:1 | `#40a02b` 2.96:1 | `#14710a` 5.96:1 |
| `document.list.2` | — | `#0969da` 5.19:1 | `#1e66f5` 4.34:1 | `#036a96` 5.78:1 |
| `document.list.3` | — | `#6e7681` 4.59:1 | `#6c6f85` 4.37:1 | `#6c664b` 5.56:1 |
| `document.quote` | — | `#8250df` 5.05:1 | `#7287fd` 2.81:1 | `#644ac9` 6.02:1 |
| `document.alert.note` | — | `#5f6368` 6.05:1 | `#4c4f69` 7.06:1 | `#1f1f1f` 15.89:1 |
| `document.alert.tip` | — | `#1a7f37` 5.08:1 | `#40a02b` 2.96:1 | `#14710a` 5.96:1 |
| `document.alert.important` | — | `#bf3989` 5.05:1 | `#e64553` 3.48:1 | `#a3144d` 7.33:1 |
| `document.alert.warning` | — | `#8a6100` 5.54:1 | `#fe640b` 2.64:1 | `#a34d14` 5.58:1 |
| `document.alert.caution` | — | `#cf222e` 5.36:1 | `#d20f39` 4.80:1 | `#cb3a2a` 4.85:1 |
| `document.link` | — | `#8250df` 5.05:1 | `#1e66f5` 4.34:1 | `#036a96` 5.78:1 |
| `document.code` | text | `#8a6100` 4.65:1 | `#4c4f69` 6.45:1 | `#a34d14` 4.67:1 |
| `document.code` | chip | `#ebebeb` 1.19:1 | `#e5e7eb` 1.09:1 | `#ebe7d8` 1.19:1 |
| `document.rule` | line | `#d0d7de` 1.45:1 | `#bcc0cc` 1.61:1 | `#6c664b` 5.56:1 |
| `document.rule` | header | `#1f2328` 15.80:1 | `#4c4f69` 7.06:1 | `#1f1f1f` 15.89:1 |
| `document.selection` | foreground | `#ffffff` 5.19:1 | `#eff1f5` 4.79:1 | `#fffbeb` 6.02:1 |
| `document.selection` | background | `#0969da` 5.19:1 | `#8839ef` 4.79:1 | `#644ac9` 6.02:1 |
| `document.search` | hit | `#d0d7de` 8.77:1 | `#bcc0cc` 3.44:1 | `#6c664b` 2.86:1 |
| `document.search` | match | `#0969da` 2.45:1 | `#8839ef` 1.15:1 | `#644ac9` 2.64:1 |
| `document.task` | done | `#1a7f37` 5.08:1 | `#40a02b` 2.96:1 | `#14710a` 5.96:1 |
| `document.task` | open | `#5b636b` 6.10:1 | `#6c6f85` 4.37:1 | `#6c664b` 5.56:1 |
| `document.syntax.keyword` | — | `#bf3989` 5.05:1 | `#e64553` 3.48:1 | `#a3144d` 7.33:1 |
| `document.syntax.string` | — | `#1b7c83` 4.93:1 | `#40a02b` 2.96:1 | `#14710a` 5.96:1 |
| `document.syntax.number` | — | `#0969da` 5.19:1 | `#8839ef` 4.79:1 | `#cb3a2a` 4.85:1 |
| `document.syntax.function` | — | `#8250df` 5.05:1 | `#1e66f5` 4.34:1 | `#644ac9` 6.02:1 |
| `document.syntax.type` | — | `#6b4800` 8.23:1 | `#df8e1d` 2.31:1 | `#036a96` 5.78:1 |
| `document.syntax.comment` | — | `#5b636b` 6.10:1 | `#7c7f93` 3.49:1 | `#6c664b` 5.56:1 |
| `document.syntax.variable` | — | `#2d333b` 12.74:1 | `#5c5f77` 5.53:1 | `#1f1f1f` 15.89:1 |
| `document.syntax.tag` | — | `#1a7f37` 5.08:1 | `#d20f39` 4.80:1 | `#846e15` 4.80:1 |


## The terminal preset

The `terminal` preset names no colour of its own: the terminal's palette is
used. What is left are the attributes every terminal has, and there are only
five of them — bold, dim, italic, underlined, reversed.

So the terminal preset tells things apart by attribute, and it says what it
can and cannot do:

- **the semantic roles are told apart.** The five semantic roles of the
  phases — `semantic.ok`, `semantic.warn`, `semantic.error`,
  `semantic.human` and `semantic.agent` — each hold a different set of
  attributes, and `semantic.info` holds a sixth. None of them holds the
  same set as `text.normal`. A finished task and a task being fixed look
  different, and so do the human lane and the agent lane.
- **the two lanes never share one.** They hold different attributes, so the
  rule that the lanes are two colours holds here too.
- **the selection is not a colour.** `text.selected_bg` is reversed video, as
  the selection always was: the shape of the selection carries the meaning,
  not a hue. The surface is nothing the terminal paints: the sidebar keeps the
  terminal's own background.
- **the roles are attributes.** `role.orchestrator` is italic and underlined,
  `role.runner` is dim and italic, and `role.reviewer` is dim and underlined:
  three shapes no semantic slot holds, so a role does not read as a phase.
- **the document loses its distinctions.** `MarkdownTheme` carries colours
  only, so every field becomes `Color::Reset`: a checked task, an unchecked
  task, a warning and a caution are painted alike. Inside the engine only its
  own modifiers survive — bold on headings and strong text, underlined on links
  among them.
- **the syntax roles are told apart outside the engine.**
  `Theme::document_style` adds an attribute to each code token's role: keyword
  bold, string underlined, number italic, function bold and underlined, type
  italic and underlined, comment dim, tag dim and italic. A variable takes none.
  The engine does not carry these; they come from `document_style` alone.
- **some roles are weaker than they would be with a colour.** `semantic.info`
  is bold and dim, so the heading is louder than the `draft` row under it,
  which is dim alone; with a colour it would be a hue of its own.
  `semantic.warn` is underlined and `semantic.error` is bold, underlined and
  reversed: loud, but not red.
- **what it cannot do:** it cannot say *which* hue a thing is, and it cannot
  tell a colour from the terminal's own foreground. The five attributes are
  enough for the eight phases and not enough for the slots: the
  weak chrome slots — the muted foreground, the dimmed foreground, the
  border, the footer and the inactive tab — all hold DIM, and the title,
  the strong text and the focused border all hold BOLD. The showing tab
  and every key label hold BOLD and REVERSED together, so those two paint
  alike. The terminal preset tells the phases apart; it does not tell the
  chrome apart.

The preset exists for terminals whose palette the reader has chosen. Where
the paint matters, one of the colour presets is the one: the `dark`, `nord`,
`catppuccin` or `dracula` preset on a dark terminal, and the `light`, `latte`
or `alucard` preset on a light one.

## The theme file

A theme of the user's own is a file under the tool's configuration home,
named by its own name: `~/.config/coding-crew/themes/<name>.toml`. It is
picked by that name, with `--theme` and in raul's Settings, beside the
presets. The name is a file's own name: a name with a path in it names no
theme.

The format is leaf's: a `[theme]` table and a `[colors]` table.

```toml
# coding-crew theme
[theme]
preset = "nord"

[colors]
chrome.title = "#eceff4"
chrome.tab_active = "#e5e9f0"
chrome.tab_inactive = "#81a1c1"
chrome.tab_index = "#434c5e"
chrome.border = "#4c566a"
chrome.border_focus = "#88c0d0"
# the footer's labels borrow the muted text: the dimmed chrome is a border grade
chrome.footer = "#d8dee9"
chrome.key = "#ebcb8b"
chrome.surface = "#20242d"
text.normal = "#e5e9f0"
text.dim = "#d8dee9"
text.strong = "#eceff4"
text.selected = "#88c0d0"
text.selected_bg = "#2a343d"
semantic.ok = "#a3be8c"
semantic.warn = "#ebcb8b"
semantic.error = "#bf616a"
# the neutral: no grey is left, so the information takes the main foreground
semantic.info = "#e5e9f0"
semantic.human = "#88c0d0"
semantic.agent = "#8fbcbb"
role.orchestrator = "#b48ead"
role.runner = "#d08770"
role.reviewer = "#81a1c1"
```

The `[theme]` table names the preset the theme was written for. It is
optional, and it never paints: a base preset with overrides is not a thing
here, so the file's own slots are the whole theme. Its value is read and
left alone — a theme written for leaf names a preset of leaf's (`ocean` is
leaf's own default, as [palettes.md](palettes.md) records it), and the
format is leaf's, so a theme written for leaf is read here all the same.
Only a value that is not a word is refused.

**Every slot gets a value.** A theme that leaves a slot unset falls back to
the default, and the screen changes between presets — which breaks the rule
that a theme changes the paint and never the words. A file with a slot
missing is refused, and the slot is named.

**Every value is a colour.** A value is `#rrggbb`. A value that is not one is
refused, and the slot is named.

**A key that is not a slot is not read.** The file may hold more than the
theme needs, and the document's twenty-seven roles are not in it: they are
derived, and a key that names one is read no more than any other key the
theme does not know.

**A name is offered only when it holds no control character.** Only a
regular file is a theme file: a folder or a pipe under the themes folder is
not one, and it is not read.

**A file whose name is a preset's name is not a theme.** The preset is not
shadowed: the built-in preset keeps its name, and while the file sits under
the home that name is not one of the themes on offer — it comes back when the
file goes. The file is named all the same, so it is never silently ignored:
the name it takes is refused with the file and the reason, as any other file
that cannot be used is. A user whose file is `dark.toml` learns that `dark`
is the preset and not their file. A file's name is its own: rename the file
to use it.

**A file that cannot be used is named.** The file and the error are named: on
the notice line, with the default preset in use, when the configuration names
it; and in the refusal, when the command line does. In raul's Settings the
theme's error has a line of its own, under the refusal a save wrote: the two
are apart, so a refusal keeps the line it wrote and both are said.

**A slot's colour paints what the slot paints.** `chrome.surface` and
`text.selected_bg` are backgrounds; every other slot paints a word, and the
colour is its foreground. The mark is the one pair: `text.selected` is the
accent, with the surface on it.

The four slots that are bold in every palette — `chrome.title`,
`chrome.tab_active`, `chrome.key` and `text.strong` — are bold in a theme
file too: the file holds colours, and the attributes are the slots' own.

### The document's palette, derived

A theme file holds the chrome's twenty-three slots. The document's
twenty-seven roles are derived from them, by one fixed mapping, and the
mapping is in `crates/theme`:

| role | side | the slot it takes |
|---|---|---|
| `document.heading.section` | — | `chrome.border_focus` |
| `document.heading.item` | — | `role.runner` |
| `document.heading.finding` | — | `chrome.key` |
| `document.text` | body | `text.normal` |
| `document.text` | emphasis | `text.strong` |
| `document.list.1` | — | `semantic.ok` |
| `document.list.2` | — | `chrome.border_focus` |
| `document.list.3` | — | `text.dim` |
| `document.quote` | — | `semantic.agent` |
| `document.alert.note` | — | `semantic.info` |
| `document.alert.tip` | — | `semantic.ok` |
| `document.alert.important` | — | `role.reviewer` |
| `document.alert.warning` | — | `semantic.warn` |
| `document.alert.caution` | — | `semantic.error` |
| `document.link` | — | `semantic.agent` |
| `document.code` | text | `semantic.warn` |
| `document.code` | chip | `chrome.surface` |
| `document.rule` | line | `chrome.border` |
| `document.rule` | header | `text.strong` |
| `document.selection` | foreground | `chrome.surface` |
| `document.selection` | background | `text.selected` |
| `document.search` | hit | `chrome.border` |
| `document.search` | match | `text.selected` |
| `document.task` | done | `semantic.ok` |
| `document.task` | open | `text.dim` |
| `document.syntax.keyword` | — | `role.reviewer` |
| `document.syntax.string` | — | `role.runner` |
| `document.syntax.number` | — | `chrome.border_focus` |
| `document.syntax.function` | — | `semantic.agent` |
| `document.syntax.type` | — | `chrome.key` |
| `document.syntax.comment` | — | `text.dim` |
| `document.syntax.variable` | — | `text.normal` |
| `document.syntax.tag` | — | `semantic.ok` |

The mapping is the one the presets follow: the three headings take three
chromatic slots, the quote and the link take the second accent, the alerts
take the semantic colours, and the code's tokens take the roles' own hues.
Two roles are the theme's own backgrounds: the code's chip is the surface,
and the mark's foreground is the surface too — the mark is the accent whole,
with the theme's own darkest step on it.

## The icons

The icons are one table, `crates/theme/src/icons.rs`, with each icon's glyph
in both sets, `nerd` and `unicode`. The names and glyphs are the spec's:
[redesign.md](redesign.md) § The icons. The chrome's pieces, the pane and the
chips, are in `crates/theme/src/chrome.rs`.

An icon decorates a word; it never replaces one. Every fact keeps its word,
and the screen says the same thing with the icons stripped.

The set is chosen with `--icons nerd|unicode` on both TUIs, then the
`CODING_CREW_ICONS` variable, then the default `nerd`. A name that is neither
set is refused. Every glyph in both sets measures one column, and the column
table pins the glyphs.

The reference font for the `nerd` set is OpenMono Nerd, Regular face (the
README's Font section names the install). The icons test checks every `nerd`
glyph against its character map, `crates/theme/fixtures/openmono-nerd-regular.txt`:
mapped, and one cell wide. The `unicode` set is the UTF-8 fallback for any other
font, so the font does not gate it.

## Rules

1. No colour is written inline. Every colour comes from a slot.
2. A slot names a role. A preset decides what the role looks like.
3. The domain knows nothing about any of this.
4. A theme changes the paint, never the words: the same screen says the same
   thing in every preset.
5. The **document's roles are slots** in this rule's sense: the theme crate
   names them, a preset decides what they look like, and the rules above bind
   them as they bind the chrome's. The chrome and the document keep their own
   vocabularies, and neither paints with the other's.
6. **A theme file holds every slot, and every value is a colour.** A theme
   that leaves a slot unset is refused, and so is a value that is not a
   colour: both are named. A theme file's document palette is derived from
   its slots by one fixed mapping.

## Not yet

- **the rest of the catalog.** Three variants wait: `frappé` and `macchiato`,
  the other flavours of one family, and `nord-light`, whose palette the
  family's own page publishes for a dark background. Their palettes are
  recorded in [palettes.md](palettes.md).
