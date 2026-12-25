---
summary: Sets the layer that new hatches are placed on.
type: String
saved: Drawing
default: "." (use the current layer)
related: HATCHLAYER, HATCH
---

## Values
| Value | Meaning |
|---|---|
| . | New hatches go on the current layer. An empty value means the same. |
| layer name | New hatches go on this layer. |

## Notes
- If [`HATCHLAYER`](HATCHLAYER-System-Variable) names a layer, new hatches go on that one.
