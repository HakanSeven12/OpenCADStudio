# OpenCADStudio - Unreleased (2026-12-21 to Present)

> **Summary:** Faster chaining of hatch boundary edges while preserving join order; DWG references load when duplicate dependency rows carry the same valid fingerprint; Faster repeat refreshes of the External References palette on large drawing sets; Ctrl+PageUp/PageDown from the numeric keypad with NumLock off switch layouts again.

## Hatch boundaries

Hatches with long edge lists could take extra time to prepare. The renderer now skips edges that cannot improve the current match and stops at the first exact join. On a synthetic 4,096-edge boundary, median chaining time fell from 14.27 ms to 0.14 ms in order and from 14.68 ms to 5.51 ms after shuffling. The resulting points and directions matched on 1,000 generated inputs. Regression tests cover ties, reversals, gaps and empty edges.

## DWG references

An attachment could appear in the reference list without its geometry when more than one FileDepList entry identified the same drawing. Matching valid fingerprints are now accepted. Tests with a generated DWG verify loading and reloading, the warning for a different drawing, and preservation of existing geometry when a duplicate has a conflicting, missing or malformed fingerprint.

## External References

Editing a drawing with the palette open could trigger a reread of every referenced drawing after the scan cache reached 64 entries. OCS now evicts individual old scans and rechecks file stamps before reuse. With 65 synthetic DWG references, median list refresh time fell from 95.69 ms to 2.79 ms and repeat reads fell from 65 to zero. Changing one file caused one reread. Tests also cover missing and reappearing nested drawings.

## Keyboard shortcuts

With NumLock off, the keypad 9 and 3 keys are PageUp and PageDown again, so Ctrl with them switches to the previous or next layout (#5327). With NumLock on, Ctrl with a keypad digit is still the digit's shortcut (#5046).
