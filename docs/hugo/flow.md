# The flow

The order the crew runs, as hugo's round section draws it: the build/review
loop on one line, with the step in flight marked with the icon of the role
that holds it. The order itself is [roles/roles.md § the
order](../roles/roles.md#the-order); the strip that draws it is
[screens.md](screens.md).

```mermaid
flowchart LR
    build["build<br/>builder"] --> self_review["self-review<br/>builder"]
    self_review --> review["review<br/>reviewer"]
    review --> remediate["remediate<br/>builder"]
    remediate --> re_review["re-review<br/>reviewer"]
    re_review --> done["done"]
```

| step | role | what runs |
|---|---|---|
| `build` | `builder` | the task is executed |
| `self-review` | `builder` | the builder reads its own work |
| `review` | `reviewer` | the external review, and the findings it raises |
| `remediate` | `builder` | the findings are fixed |
| `re-review` | `reviewer` | the fixed work is reviewed again |
| `done` | — | the task is finished |

The strip draws the loop as one line: `build → self-review → review →
remediate → re-review → done`. The step in flight carries the icon of the
role that holds it and the spinner — `⠋ 󰈈 review` — and the rest of the flow
is dim. The step is the one the task in flight's status names: `executing`
is the build, `code-review` the review, `remediating` the fix. With no task in
flight the flow is drawn as it is, with nothing marked.

A review that raises findings sends the task to the fix, and the fix sends it
to the review again: the loop turns on `review → remediate → re-review`. A
review that escalates leaves the loop at `needs-human`, and a human decides
([roles/roles.md § the order](../roles/roles.md#the-order)).
