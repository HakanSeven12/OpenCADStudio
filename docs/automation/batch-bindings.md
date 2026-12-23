# Dependent batch steps

Each batch step may bind operation parameters to an earlier completed step's
response. `step` is zero-based; `path` is an RFC 6901 JSON Pointer into the
corresponding entry in `results`. Values retain their JSON types.

Read-only inspection operations (`query`, `blocks`, `takeoff`, `check_clearances`,
`measure`, `measure_text`, `records`, `state`, `layers`, `layouts`, `hatch_patterns`,
etc.) are also valid batch steps, so a single batch can inspect, bind fields from the
read response, and mutate without extra round-trips.

For example, after a step that returns `result.handles`, group those entities:

```json
{"op":"group_create","name":"walls","bindings":{"handles":{"step":0,"path":"/result/handles"}}}
```

Use the actual result shape of the source operation. State and changes are stored
separately from step results and cannot be referenced through these bindings.
Only declared operation parameters may be bound. A parameter cannot have both
a literal value and a binding. Forward references and references to the current
step are rejected before dispatch, as are malformed bindings and invalid static
parameters. Resolved parameters receive normal operation validation before use.

An unavailable path, unsuccessful source, or invalid resolved type fails the
dependent step and stops the batch. A plain batch is not a transaction: earlier
changes remain applied. Retrying the same request and request_id returns the
retained failure without replaying earlier steps. Keep the same request_id when
resuming a running batch. Use response_detail `summary` to reduce output, and
read `batch_result` to retrieve retained details without executing anything.

## Atomic batches and assertions

Set `"atomic": true` (with an optional `"label"` for the undo history) to run
the steps inside one held transaction. The whole batch then commits as a
single undo step; any step failure, assertion failure, cancellation or failed
commit rolls it back, leaving no trace in the drawing or the undo history
(`rolled_back: true`; the commit result, when present, is under
`transaction`). Interactive steps, operations that replace, switch or close
the document, file-writing operations (`save`, `plot`, `wblock`, ...),
cross-document copies, undo/redo and plugin calls are refused in an atomic
batch.

Assertions are inline, self-verifying checks. Each one is
`{"check": <batchable read request>, "path": <JSON Pointer, default "">, <one operator>: <expected>}`
with exactly one operator: `equals`, `not_equals`, `exists`, `not_exists`,
`contains`, `at_least`, `at_most`, `in`, `starts_with`, `ends_with`. Numbers
compare numerically (`1` equals `1.0`); a missing path fails every operator
except `exists`/`not_exists`. Three places accept them:

- Batch-level `"require"`: checked before the first step (and before an atomic
  transaction opens). A failure runs nothing.
- Batch-level `"expect"`: checked after the last step, before an atomic batch
  commits.
- Per-step `"expect"`: checked right after that step succeeds; omit `check`
  to test the step's own result (the same object bindings read), or supply a
  `check` read to test fresh state. Works in plain batches too, where a failed
  expectation stops the batch without rolling anything back.

A failed assertion stops the batch with `code: "assertion_failed"` and an
`assertions` array naming the operator, path, expected and actual values. In
`summary` detail the assertion failure is repeated in `attention`.

```json
{"op":"batch","request_id":"walls-1","atomic":true,"label":"Walls",
 "require":[{"check":{"op":"layers"},"path":"/count","at_least":1}],
 "steps":[{"op":"entities_create","entities":[{"type":"Line","start":[0,0],"end":[10,0]}],
            "expect":[{"path":"/result/handles/0","exists":true}]}],
 "expect":[{"check":{"op":"query","type":"Line"},"path":"/count","at_least":1}]}
```

## Held transactions and checkpoints

The same held transaction is available step by step with `tx_begin` (its
`request_id` is the transaction id, optional `label`), `tx_commit` and
`tx_rollback` (optional `tx_id`). Only one transaction may be open at a time
across all documents; other clients get `transaction_busy`, a wrong `tx_id`
gets `transaction_mismatch`, and undo/redo, document switch/close, save and
checkpoint operations are refused while one is open. A transaction rolls
itself back after 10 minutes or when the user interacts at the screen.
`state.transaction` and `checkpoint_list` report an open transaction.

`checkpoint_save` records a named mark at the current position on the active
document's undo stream (at most 32 per document, oldest evicted, `evicted`
names any victim). `checkpoint_restore` moves along undo/redo to the mark and
fails with `checkpoint_not_found` or `stale_checkpoint` (trimmed or branched
away). `checkpoint_discard` forgets a mark; `checkpoint_list` (a read) lists
them with the undo/redo depths. Checkpoints are marks, not copies, so they
stay cheap and die with the history they point into.
