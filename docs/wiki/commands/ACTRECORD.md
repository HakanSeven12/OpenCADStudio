---
summary: Records what you do as a script, which SCRIPT can run again.
related: ACTSTOP, ACTUSERINPUT, SCRIPT
---

## Usage
1. Run the command. The recording starts.
2. Work as usual: type, click points, pick objects, use the ribbon.
3. Run [`ACTSTOP`](ACTSTOP-Command) and give the script a name.
4. [`SCRIPT`](SCRIPT-Command) runs the recorded steps again, in this drawing or in another one.

## What is recorded
- Each command with its answers, one per row.
- Clicked points as coordinates in the current UCS, also when they came from an object snap or a typed distance.
- Picked objects as the point where they were picked, and windows as `W` or `C` with their two corners.
- Objects that were selected before a command, as a [`SELECT`](SELECT-Command) in front of it.

## Notes
- A command that you cancel before it changes anything is left out.
- Steps without a command-line form cannot be repeated by a script: moving a grip, editing a text that is there already, or a change in a dialog or in the Properties palette. For the first two the script gets a remark (a row that starts with `;`) in their place.
- `'ACTUSERINPUT` in the middle of a command makes the script ask for the next answer. See [`ACTUSERINPUT`](ACTUSERINPUT-Command).
- The script is a text file. You can change it in any editor.
