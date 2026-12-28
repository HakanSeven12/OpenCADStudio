---
summary: Places a review note, a reviewer's comment at a point in the drawing that does not plot.
related: REVCLOUD, EATTEDIT, ATTDISP
ribbon: Annotate tab › Markup panel
---

## Usage
1. At `REVIEWNOTE  Specify note location or [Resolved]:`, pick the point the comment is about. When the space already has a note, the prompt also offers **Size**.
2. In the **Review Note** dialog, type the comment and click **OK**.

Select one note to see its conversation in a card beside the marker; **Edit** on the card opens the dialog. The card only shows the note: selecting it changes nothing in the drawing. A click anywhere outside the card folds it away and leaves the note selected; click the marker, or select the note again, to open it.

To reply to a note, double-click its marker, or select only the note and run `REVIEWNOTE`. The **Review Note** dialog shows the conversation:

- Type a reply and click **Reply** to add it as a new entry. The earlier entries stay as they are.
- **Resolve** marks the note resolved at once, with any reply you typed; **Reopen** marks it open again.
- **Edit text** shows the whole conversation as text, to correct an earlier entry; **Save** keeps the change. **Show entries** goes back to the list.

Each of these is one undo step. **Reply** with an empty box changes nothing.

The note shows as a small marker on the layer `REVIEW-NOTES`. The command makes the layer when the drawing does not have it, with plotting off. Turn the layer off or freeze it to hide all notes.

## Resolved notes
A resolved note's marker draws dimmed. At the first prompt, type `R` (**Resolved**) to hide the resolved notes, or to show them again. Hidden notes neither draw nor pick, in every open drawing, and nothing in the drawing changes; the choice is kept with your settings. Other programs show resolved notes like open ones; only their `STATUS` attribute differs.

## Marker size
All new notes in a space get the same marker size. The first note is about 24 pixels wide at the zoom where you place it, and the next notes take its size at any zoom. Model space and each layout have a size of their own, because a layout is in paper units.

To change the size, type `S` (**Size**) at the first prompt, then the marker width in drawing units. Every note in the space gets that size, in one undo step, and each marker stays at its point. Press Enter to accept the size shown: this makes notes of different sizes, as in an older drawing, the same size. When the notes differ, the size shown is the one that most of them have.

Notes on a locked layer keep their size, and the command line says how many.

## The conversation
A note keeps its conversation as text, one entry after another, with one blank line between them. Each entry starts with the author and the date:

```text
Reviewer Name, 2026-12-17:
Wall thickness does not match section A-A.

Drafter Name, 2026-12-18:
Fixed in rev C, see detail 4.
```

The author is the name in **Options** › **Review Notes** › **Name on review notes**. When that is empty, the computer's user name is used. When neither gives a name, the dialog asks for one and keeps it in Options.

## Notes
- A note is an ordinary block reference (the block `REVIEWNOTE`) with two invisible attributes: `COMMENT` holds the conversation and `STATUS` holds `OPEN` or `RESOLVED`. Other programs show the marker and keep the conversation. Their attribute editor shows the text, and you can add an entry there in the same form.
- When [`ATTDISP`](ATTDISP-System-Variable) is ON, all invisible attributes show, so the conversations show as text in the drawing. The note layer still hides them.
- The marker is a normal block reference: move, copy or erase it with the usual commands. Other programs show it at the same size. A copy takes the conversation with it.
- Placing a note is one undo step.
- DWG before 2018 and DXF R14 have no multiline attributes. A save in one of them keeps each conversation as a single-line attribute, with its line breaks as `\P` codes: Open CAD Studio still reads it as entries, but other programs show it on one line. The save warns first.
