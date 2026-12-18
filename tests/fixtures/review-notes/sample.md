Synthetic sample for review notes. Written by Open CAD Studio as DWG 2018 with
the ignored test `write_review_notes_sample`
(`OCS_REVIEW_NOTES_SAMPLE=<path> cargo test --lib write_review_notes_sample -- --ignored`).
It holds no customer drawing content.

Model space has four inserts of the block `REVIEWNOTE` on the layer
`REVIEW-NOTES` (plotting off), from left to right:

1. At (0, 0): open, one entry.
2. At (5, 0): open, two entries (a reply by "Drafter").
3. At (10, 0): resolved, two entries.
4. At (15, 0): open. Its COMMENT is as another program's attribute editor may
   leave it: a line before the first entry header, and a colour code in the
   entry text.

The block definition carries XData under the registered application
`OCSREVIEWNOTE`. Both attributes (`COMMENT`, multiline, and `STATUS`) are
invisible.

To check it in another program: open the file, run an audit and an attribute
sync on the block, save it, and send the saved file back. The saved file then
becomes a round-trip test case.
