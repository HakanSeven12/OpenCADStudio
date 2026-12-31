---
summary: Makes a recorded script ask for the next answer instead of repeating it.
related: ACTRECORD, ACTSTOP, SCRIPT
---

## Usage
1. Start a recording with [`ACTRECORD`](ACTRECORD-Command) and a command, such as [`CIRCLE`](CIRCLE-Command).
2. At the prompt whose answer should be asked for, type `'ACTUSERINPUT`.
3. Answer the prompt. In the script a backslash (`\`) takes the place of your answer.

When the script runs, it stops there, waits for a point or a value, and goes on with the next row.
