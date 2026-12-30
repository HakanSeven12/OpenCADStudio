---
summary: Sets the layer that new construction lines and rays are placed on.
type: String
saved: Drawing
default: "." (use the current layer)
related: XLINE, RAY, DIMLAYER, TEXTLAYER, HATCHLAYER
---

## Values
| Value | Meaning |
|---|---|
| . | New construction lines and rays go on the current layer. An empty value means the same. |
| layer name | New construction lines (`XLINE`) and rays (`RAY`) go on this layer. If the layer does not exist, it is created when the first one is placed. |

## Notes
- If the value is not a valid layer name, they go on the current layer.
- Type `XLINELAYER` with no value to see the current setting and enter a new one.
