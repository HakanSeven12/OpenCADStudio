# OpenCADStudio - Unreleased (2026-12-21 to Present)

> **Summary:** DWG references load when duplicate dependency rows carry the same valid fingerprint.

## DWG references

An attachment could appear in the reference list without its geometry when more than one FileDepList entry identified the same drawing. Matching valid fingerprints are now accepted. Tests with a generated DWG verify loading and reloading, the warning for a different drawing, and preservation of existing geometry when a duplicate has a conflicting, missing or malformed fingerprint.
