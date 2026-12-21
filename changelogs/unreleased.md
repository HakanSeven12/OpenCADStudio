# OpenCADStudio - Unreleased (2026-12-21 to Present)

> **Summary:** Faster chaining of hatch boundary edges while preserving join order.

## Hatch boundaries

Hatches with long edge lists could take extra time to prepare. The renderer now skips edges that cannot improve the current match and stops at the first exact join. On a synthetic 4,096-edge boundary, median chaining time fell from 14.27 ms to 0.14 ms in order and from 14.68 ms to 5.51 ms after shuffling. The resulting points and directions matched on 1,000 generated inputs. Regression tests cover ties, reversals, gaps and empty edges.
