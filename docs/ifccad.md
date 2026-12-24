# Experimental IFCCAD drawings in IFCX

OCS reads and writes CAD drawings in the experimental IFCCAD profile of IFCX. The
format list offers them twice, with the same contents:

- **IFCCAD (.ifccad)** is compressed CBOR unless you choose otherwise. New files
  use `.ifccad`.
- **IFCX (.ifcx)** is always plain JSON, the form other IFCX programs read. Choose
  it in Save As, or as the default save format in Options. A plugin asks for it
  with `default_save_format = "IFCX"`.

The extension you type in the file dialog decides, also when another type is
selected in its list. The underlying IFCX JSON structure is unchanged. Neither
choice means that OCS can open every IFCX document or BIM geometry representation.

buildingSMART's IFCX examples, such as Hello Wall, contain building-model
information and geometry. They do not contain an IFCCAD drawing that the current
OCS reader can open. This is an unsupported content type, not evidence that the
example is broken or has no geometry.

## Encoding and compression

**Save As → IFCCAD (.ifccad)** offers **CBOR** (binary) and **JSON** (text).
**Compress (Zstd)** uses level 3. New saves from other formats start with
CBOR and compression enabled. Choose JSON and clear compression to inspect
the text. All four combinations keep the same extension. Open them directly.
Older builds may be unable to read compressed or binary drawings.

Opening checks the contents, including when restoring a backup. Regular Save
retains the drawing's encoding and compression. Save As starts with those
settings for an existing IFCCAD drawing. The experimental-format notice appears
at your first save as IFCCAD, not for every drawing. Conversion loss checks
always apply.

## Try the current drawing workflow

1. Open a DWG/DXF drawing or create a small drawing in OCS.
2. Keep the original and a separate DWG/DXF copy.
3. Choose **Save As → IFCCAD**. Check the encoding, compression and alpha notice.
4. Expand any conversion warnings to review the details. Choose **Save** to accept
   the listed losses and open the system file picker. Cancelling leaves the
   drawing unchanged. Subsequent saves of the same drawing to the same file and
   version only ask about new warnings.
5. Reopen the `.ifccad` file with the same OCS version and inspect the result.

The [IFCCAD Explorer](https://ifccad-explorer.open-aec.com/) provides drawing
examples and conversion inspection. Its current reader and examples may use a
different profile version from an installed OCS release. Use examples explicitly
qualified for the profile supported by that OCS build; the file extension alone
does not establish compatibility. See the
[IFCCAD project](https://github.com/OpenAEC-Foundation/ifccad) for profile contracts
and versioned source releases.

## Retained MLINEs

ModelSpace MLINEs that cannot be reconstructed appear as retained entities
without geometry in the command line. Save as IFCCAD to carry their records
forward. WBLOCK of the entire drawing uses the same restriction and preserves
the retained records in IFCCAD output. Exporting a selected block or set of
objects still exports the selection.

## Alpha compatibility

**For testing only.** The profile is under active development. A later OCS release
may not open a file saved today. Backward compatibility and automatic or manual
migration tools are not guaranteed. Do not use an experimental `.ifccad` drawing as
the only retained copy or for long-term archiving.

OCS asks for acknowledgement once, before your first interactive save as IFCCAD or
IFCX. The Save As dialog also identifies the experimental status. The same dialog always explains alpha compatibility first and then lists any
conversion losses. Its save button confirms the displayed warning and losses together.
Autosave recovery and headless operations do not wait for this interactive modal;
the same alpha limitations still apply to all IFCCAD output.

This is the [IFCCAD alpha policy](https://github.com/OpenAEC-Foundation/ifccad/blob/main/docs/alpha-compatibility.md),
not a compatibility policy for every IFCX application or profile.

## Opening diagnostics

- **No IFCCAD drawing:** no supported CAD drawing content was found. BIM viewing,
  BIM-to-CAD conversion and projection generation need a separate future route.
- **Unsupported IFCX or IFCCAD profile version:** the file identifies a version
  this build does not support. Use the application version that created it or
  return to the original drawing. Updating OCS is not a guaranteed migration.
- **Other read failure:** malformed or unsupported input remains a read failure.

Technical reader details remain available in each error. Successful production
reads and strict drawing validation remain authoritative; explanatory inspection
of a failed input does not validate it as general IFCX or a valid BIM model.

## Future BIM workflows

Viewing BIM as a reference, generating plans/sections/elevations, semantic source
links and updating generated drawings are separate design work under
[OCS #763](https://github.com/HakanSeven12/OpenCADStudio/issues/763). The current
IFCCAD choice does not implement or promise those workflows.
