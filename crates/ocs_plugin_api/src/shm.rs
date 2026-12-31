//! Shared-memory document view for out-of-process plugins.
//!
//! The host owns a memory-mapped file that contains a small, read-only,
//! rkyv-serialized view of the active document. The plugin maps the same file
//! read-only and reads entity/layer data directly from the mapping without
//! copying the full `Document` into its own address space.
//!
//! This module is generic over the payload type so that the V3 simplified view
//! and the V4 bincode-per-entity view can share the same double-buffered
//! control-page logic.
//!
//! Key types:
//!
//! - [`DocumentSnapshotStore<T>`] — host-side, file-backed double buffer. Call
//!   [`DocumentSnapshotStore::publish`] to atomically swap the active segment and
//!   increment the version.
//! - [`SharedDocumentReader<T>`] — plugin-side read-only mapping.
//! - [`DocumentViewInfo`] — path + version returned to the plugin so it can
//!   open the mapping.
//! - [`DocumentViewData`] / [`DocumentViewDataV4`] — concrete snapshot payloads
//!   for V3 and V4.
//!
//! The control page at the start of the mapping stores magic, version, active
//! segment, and length. The two snapshot segments follow it. Publishing writes
//! to the inactive segment, then flips the active segment atomically.

use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use document::{Document, EntityType, Handle};
use memmap2::{Mmap, MmapMut, MmapOptions};
use rkyv::ser::Serializer;
use rkyv::ser::serializers::{
    AllocScratch, CompositeSerializer, FallbackScratch, HeapScratch, SharedSerializeMap,
    WriteSerializer,
};
use rkyv::{Archive, Deserialize, Serialize, check_archived_root};

use crate::host::{DocumentReader, ReaderEntity, ReaderEntityKind, ReaderPoint};

/// Magic number identifying a valid control page.
const CONTROL_MAGIC: u32 = 0x4F_43_53_44; // "OCSD"

/// Size of the control region at the start of the mapping. Must be enough for
/// `ControlPage` and aligned to a typical page boundary so the snapshot segments
/// that follow are naturally aligned for rkyv.
const CONTROL_SIZE: usize = 4096;
/// The mapping is a sparse file sized to the drawing; this only guards
/// against a corrupt size.
const MAX_SNAPSHOT_SIZE: usize = if usize::BITS >= 64 {
    64 * 1024 * 1024 * 1024
} else {
    1024 * 1024 * 1024
};

/// Information sent to the plugin so it can open the shared mapping.
#[derive(Debug, Clone)]
pub struct DocumentViewInfo {
    /// Absolute path to the memory-mapped file.
    pub path: String,
    /// Snapshot version at the time the view was opened.
    pub version: u64,
}

/// Marker trait for types that can be placed in a shared-memory snapshot.
///
/// Implementers provide rkyv serialization/deserialization without exposing
/// rkyv's generic serializer types in the public API.
pub trait SnapshotData: Clone + std::fmt::Debug + Send + Sync + 'static {
    /// The archived (zero-copy) type returned by [`Self::check_bytes`].
    type Archived: 'static;

    /// Serialize `self` into rkyv bytes.
    fn to_rkyv_bytes(&self) -> io::Result<Vec<u8>>;

    /// Validate `bytes` and return a reference to the archived type.
    fn check_rkyv_bytes(bytes: &[u8]) -> Option<&Self::Archived>;
}

type ByteSerializer = CompositeSerializer<
    WriteSerializer<Vec<u8>>,
    FallbackScratch<HeapScratch<256>, AllocScratch>,
    SharedSerializeMap,
>;

/// The bytes of `rkyv::to_bytes`, written straight into the `Vec` that is
/// returned: `AlignedVec::into_vec` copies them all once more.
fn rkyv_bytes<T: Serialize<ByteSerializer>>(value: &T) -> io::Result<Vec<u8>> {
    let mut serializer = ByteSerializer::new(
        WriteSerializer::new(Vec::new()),
        Default::default(),
        Default::default(),
    );
    serializer
        .serialize_value(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    Ok(serializer.into_components().0.into_inner())
}

/// Host-side, file-backed double buffer for the document view.
///
/// The buffer's own control state is HOST-PRIVATE: the host tracks which
/// segment is active in `shadow_active` and never derives it from the shared
/// control page, so a plugin that scribbles into the control region cannot
/// steer the host's next publication into arbitrary memory (it can only
/// corrupt what the PLUGIN reads, which is the plugin's own problem).
pub struct DocumentSnapshotStore<T: SnapshotData> {
    path: PathBuf,
    mmap: MmapMut,
    segment_size: usize,
    current_version: u64,
    current_seq: u64,
    /// Host-private index of the currently published segment (0 or 1).
    shadow_active: usize,
    _phantom: std::marker::PhantomData<T>,
}

impl<T: SnapshotData> DocumentSnapshotStore<T> {
    /// Create a new store for `tab_id`. `segment_size` is the maximum size of one
    /// snapshot buffer; the file is sized to hold two segments plus the control
    /// page.
    pub fn new(tab_id: u64, segment_size: usize) -> io::Result<Self> {
        let segment_size = segment_size.checked_next_multiple_of(4096).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "snapshot segment size overflow",
            )
        })?;
        let total = segment_size
            .checked_mul(2)
            .and_then(|segments| CONTROL_SIZE.checked_add(segments))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "snapshot mapping size overflow",
                )
            })?;
        if total > MAX_SNAPSHOT_SIZE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "snapshot mapping size {total} exceeds maximum {} MiB",
                    MAX_SNAPSHOT_SIZE / 1024 / 1024
                ),
            ));
        }
        static STORE_ID: AtomicUsize = AtomicUsize::new(0);
        let id = STORE_ID.fetch_add(1, Ordering::Relaxed);
        // Exclusive creation under a CSPRNG-suffixed name: nobody can
        // pre-create the path (an attacker's symlink is never followed —
        // O_NOFOLLOW on Unix, atomic create-new semantics everywhere), and on
        // Unix the file is owner-only outright instead of opened wide and
        // chmodded afterwards. The snapshot path IS disclosed to the plugin,
        // so a same-user plugin writing into a snapshot it was handed is
        // expected; another user's process can no longer forge or hijack it.
        let mut file = None;
        let mut path = None;
        for _ in 0..5 {
            let candidate = Self::temp_path(tab_id, id);
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
                options.custom_flags(libc::O_NOFOLLOW);
            }
            match options.open(&candidate) {
                Ok(f) => {
                    file = Some(f);
                    path = Some(candidate);
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        let Some(file) = file else {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "cannot create a unique snapshot path",
            ));
        };
        let path = path.expect("an opened file implies its path");
        file.set_len(total as u64)?;

        // SAFETY: this process has just created the file (`create_new`) and
        // given it `total` bytes. Readers map it read-only.
        let mut mmap = unsafe { MmapOptions::new().len(total).map_mut(&file)? };
        let control = ControlPage::from_bytes_mut(&mut mmap);
        control.magic.store(CONTROL_MAGIC, Ordering::Relaxed);
        control.version.store(0, Ordering::Relaxed);
        control.active_segment.store(0, Ordering::Relaxed);
        control.active_len.store(0, Ordering::Relaxed);
        control.seq.store(0, Ordering::Release);
        mmap.flush()?;

        Ok(Self {
            path,
            mmap,
            segment_size,
            current_version: 0,
            current_seq: 0,
            shadow_active: 0,
            _phantom: std::marker::PhantomData,
        })
    }

    fn temp_path(tab_id: u64, id: usize) -> PathBuf {
        let mut path = std::env::temp_dir();
        let mut suffix = [0u8; 8];
        if getrandom::fill(&mut suffix).is_err() {
            suffix = [0u8; 8];
        }
        path.push(format!(
            "ocs_plugin_doc_v4_{}_{}_{}_{}_{:016x}.bin",
            std::process::id(),
            tab_id,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            id,
            u64::from_le_bytes(suffix),
        ));
        path
    }

    /// Path the plugin should open to access the mapping.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The largest snapshot one segment holds.
    pub fn segment_size(&self) -> usize {
        self.segment_size
    }

    /// Serialize `data` into the inactive segment and atomically publish it.
    pub fn publish(&mut self, data: &T) -> io::Result<()> {
        self.publish_bytes(&data.to_rkyv_bytes()?)
    }

    /// Publish bytes already serialized with [`SnapshotData::to_rkyv_bytes`].
    pub fn publish_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() > self.segment_size {
            return Err(io::Error::new(
                io::ErrorKind::OutOfMemory,
                format!(
                    "document view {} bytes exceeds segment size {}",
                    bytes.len(),
                    self.segment_size
                ),
            ));
        }

        // The inactive segment comes from HOST-PRIVATE state, never from the
        // shared control page (see the struct docs).
        let inactive = 1 - self.shadow_active;
        let offset = CONTROL_SIZE + inactive * self.segment_size;

        // Begin seqlock critical section (odd sequence) before mutating payload.
        self.current_seq = self.current_seq.wrapping_add(1);
        ControlPage::from_bytes_mut(&mut self.mmap)
            .seq
            .store(self.current_seq, Ordering::SeqCst);
        std::sync::atomic::fence(Ordering::SeqCst);

        self.mmap[offset..offset + bytes.len()].copy_from_slice(bytes);
        let control = ControlPage::from_bytes_mut(&mut self.mmap);
        // Ensure the plugin sees the new length and segment before the new version/even seq.
        control
            .active_len
            .store(bytes.len() as u64, Ordering::Release);
        control
            .active_segment
            .store(inactive as u8, Ordering::Release);
        self.shadow_active = inactive;
        self.current_version = self.current_version.wrapping_add(1);
        control
            .version
            .store(self.current_version, Ordering::Release);
        self.current_seq = self.current_seq.wrapping_add(1);
        control.seq.store(self.current_seq, Ordering::Release);
        Ok(())
    }

    /// Current published version (host-private; the shared control page is
    /// written for readers but never trusted back by the host).
    pub fn version(&self) -> u64 {
        self.current_version
    }
}

impl<T: SnapshotData> Drop for DocumentSnapshotStore<T> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Plugin-side read-only mapping of the host's document view.
///
/// Reads copy a verified snapshot into a private aligned buffer via the
/// control page's seqlock (`seq`), so an untrusted or concurrently-mutated
/// shared mapping can never cause `rkyv` TOCTOU validation bypasses or aliasing.
pub struct SharedDocumentReader<T: SnapshotData> {
    mmap: Mmap,
    segment_size: usize,
    cached_version: u64,
    snapshot: rkyv::AlignedVec,
    _phantom: std::marker::PhantomData<T>,
}

impl<T: SnapshotData> SharedDocumentReader<T> {
    /// Open the file at `path` read-only, map it, and latch any already-published
    /// snapshot into the private buffer.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("snapshot path is not a regular file: {}", path.display()),
            ));
        }
        let file_len = metadata.len();
        if file_len < CONTROL_SIZE as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "snapshot file size {file_len} is smaller than control region {CONTROL_SIZE}"
                ),
            ));
        }
        if file_len > MAX_SNAPSHOT_SIZE as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "snapshot file size {} exceeds maximum {} MiB; refusing to mmap",
                    file_len,
                    MAX_SNAPSHOT_SIZE / 1024 / 1024
                ),
            ));
        }
        let file_len = usize::try_from(file_len).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "snapshot file size is unsupported",
            )
        })?;
        // SAFETY: the mapping is read-only and no longer than the file was a
        // moment ago; the host never shortens the file. It may write to it
        // meanwhile, so what is read is copied out under `seq` and checked
        // before it is used.
        let mmap = unsafe { MmapOptions::new().len(file_len).map(&file)? };
        let segment_size = (file_len - CONTROL_SIZE) / 2;
        let mut reader = Self {
            mmap,
            segment_size,
            cached_version: 0,
            snapshot: rkyv::AlignedVec::new(),
            _phantom: std::marker::PhantomData,
        };
        reader.refresh();
        Ok(reader)
    }

    /// Check whether the host has published a newer snapshot.
    pub fn has_new_version(&self) -> bool {
        let control = ControlPage::from_bytes(&self.mmap);
        if control.magic.load(Ordering::Acquire) != CONTROL_MAGIC {
            return false;
        }
        control.version.load(Ordering::Acquire) != self.cached_version
    }

    fn copy_consistent_snapshot(&self) -> Option<(u64, rkyv::AlignedVec)> {
        let control = ControlPage::from_bytes(&self.mmap);
        for _ in 0..64 {
            if control.magic.load(Ordering::Acquire) != CONTROL_MAGIC {
                return None;
            }
            let seq1 = control.seq.load(Ordering::Acquire);
            if seq1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let version = control.version.load(Ordering::Acquire);
            let active = control.active_segment.load(Ordering::Acquire) as usize;
            let len = usize::try_from(control.active_len.load(Ordering::Acquire)).ok()?;
            if active > 1 || len == 0 || len > self.segment_size {
                return None;
            }
            let offset = active
                .checked_mul(self.segment_size)
                .and_then(|o| CONTROL_SIZE.checked_add(o))?;
            let end = offset.checked_add(len)?;
            if end > self.mmap.len() {
                return None;
            }

            let mut buf = rkyv::AlignedVec::with_capacity(len);
            buf.extend_from_slice(&self.mmap[offset..end]);
            std::sync::atomic::fence(Ordering::SeqCst);
            let seq2 = control.seq.load(Ordering::Acquire);
            if seq1 == seq2 {
                if T::check_rkyv_bytes(&buf).is_some() {
                    return Some((version, buf));
                }
                return None;
            }
            std::hint::spin_loop();
        }
        None
    }

    /// Copy any newly published snapshot into the private buffer and update
    /// the cached version.
    pub fn refresh(&mut self) {
        if let Some((version, buf)) = self.copy_consistent_snapshot() {
            self.snapshot = buf;
            self.cached_version = version;
        } else {
            let control = ControlPage::from_bytes(&self.mmap);
            if control.magic.load(Ordering::Acquire) != CONTROL_MAGIC
                || control.active_len.load(Ordering::Acquire) == 0
            {
                self.snapshot.clear();
                self.cached_version = 0;
            }
        }
    }

    fn archived(&self) -> Option<&T::Archived> {
        if self.snapshot.is_empty() {
            return None;
        }
        T::check_rkyv_bytes(&self.snapshot)
    }
}

impl<T: SnapshotData> SharedDocumentReader<T> {
    /// Public accessor for the archived payload. Used by V4 consumers that
    /// need typed access to `DocumentViewDataV4` entities.
    pub fn payload(&self) -> Option<&T::Archived> {
        self.archived()
    }
}

impl SharedDocumentReader<DocumentViewData> {
    /// V3 convenience accessor for the entity count.
    pub fn entity_count(&self) -> usize {
        if self.has_new_version() {
            if let Some((_, fresh)) = self.copy_consistent_snapshot() {
                return DocumentViewData::check_rkyv_bytes(&fresh)
                    .map(|doc| doc.entities.len())
                    .unwrap_or(0);
            }
        }
        self.archived().map(|doc| doc.entities.len()).unwrap_or(0)
    }
}

impl DocumentReader for SharedDocumentReader<DocumentViewData> {
    fn entity_count(&self) -> usize {
        if self.has_new_version() {
            if let Some((_, fresh)) = self.copy_consistent_snapshot() {
                return DocumentViewData::check_rkyv_bytes(&fresh)
                    .map(|doc| doc.entities.len())
                    .unwrap_or(0);
            }
        }
        self.archived().map(|doc| doc.entities.len()).unwrap_or(0)
    }

    fn for_each_entity(&self, f: &mut dyn FnMut(ReaderEntity<'_>)) {
        let fresh = self
            .has_new_version()
            .then(|| self.copy_consistent_snapshot())
            .flatten()
            .map(|(_, buf)| buf);
        let doc = match fresh.as_deref() {
            Some(bytes) => DocumentViewData::check_rkyv_bytes(bytes),
            None => self.archived(),
        };
        let Some(doc) = doc else { return };
        for entity in doc.entities.iter() {
            let handle = Handle::new(entity.handle);
            let kind = ReaderEntityKind::from_u8(entity.kind);
            let layer_name: &str = entity.layer_name.as_str();
            let point = entity.point.as_ref().map(|p| ReaderPoint {
                x: p.x,
                y: p.y,
                z: p.z,
            });
            f(ReaderEntity {
                handle,
                kind,
                layer_name,
                point,
            });
        }
    }

    fn layer_name(&self, handle: Handle) -> Option<&str> {
        let doc = self.archived()?;
        let handle_val = handle.value();
        doc.layers
            .iter()
            .find(|layer| layer.handle == handle_val)
            .map(|layer| layer.name.as_str())
    }

    fn app_id_name(&self, handle: Handle) -> Option<&str> {
        let doc = self.archived()?;
        let handle_val = handle.value();
        doc.app_ids
            .iter()
            .find(|app| app.handle == handle_val)
            .map(|app| app.name.as_str())
    }
}

/// V3 alias: host-side snapshot store for the simplified document view.
pub type DocumentSnapshotStoreV3 = DocumentSnapshotStore<DocumentViewData>;

/// V3 alias: plugin-side reader for the simplified document view.
pub type SharedDocumentReaderV3 = SharedDocumentReader<DocumentViewData>;

/// Raw control page shared between host and plugin.
#[repr(C, align(8))]
struct ControlPage {
    magic: AtomicU32,
    _pad0: [u8; 4],
    version: AtomicU64,
    active_len: AtomicU64,
    active_segment: AtomicU8,
    _pad1: [u8; 7],
    seq: AtomicU64,
}

impl ControlPage {
    fn from_bytes(mmap: &[u8]) -> &Self {
        assert!(mmap.len() >= std::mem::size_of::<Self>());
        assert_eq!(mmap.as_ptr() as usize % std::mem::align_of::<Self>(), 0);
        // SAFETY: the bytes are long enough and aligned (checked above), any
        // bit pattern is a valid page of integers and atomics, and the
        // result borrows `mmap`.
        unsafe { &*(mmap.as_ptr() as *const Self) }
    }

    fn from_bytes_mut(mmap: &mut [u8]) -> &mut Self {
        assert!(mmap.len() >= std::mem::size_of::<Self>());
        assert_eq!(mmap.as_ptr() as usize % std::mem::align_of::<Self>(), 0);
        // SAFETY: as in `from_bytes`, and the pointer comes from the
        // exclusive borrow of `mmap`.
        unsafe { &mut *(mmap.as_mut_ptr() as *mut Self) }
    }
}

// ── V3 simplified document view ─────────────────────────────────────────────

/// Serializable document view. This is the only data type placed in shared
/// memory, so it must contain no pointers into host memory.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
#[archive(check_bytes)]
pub struct DocumentViewData {
    pub layers: Vec<LayerView>,
    pub app_ids: Vec<AppIdView>,
    pub entities: Vec<EntityView>,
}

impl From<&Document> for DocumentViewData {
    fn from(doc: &Document) -> Self {
        Self {
            layers: doc.layers.iter().map(LayerView::from).collect(),
            app_ids: doc.app_ids.iter().map(AppIdView::from).collect(),
            entities: doc.entities().map(EntityView::from).collect(),
        }
    }
}

impl SnapshotData for DocumentViewData {
    type Archived = ArchivedDocumentViewData;

    fn to_rkyv_bytes(&self) -> io::Result<Vec<u8>> {
        rkyv_bytes(self)
    }

    fn check_rkyv_bytes(bytes: &[u8]) -> Option<&Self::Archived> {
        check_archived_root::<Self>(bytes).ok()
    }
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
#[archive(check_bytes)]
pub struct LayerView {
    pub handle: u64,
    pub name: String,
}

impl From<&document::tables::Layer> for LayerView {
    fn from(layer: &document::tables::Layer) -> Self {
        Self {
            handle: layer.handle.value(),
            name: layer.name.clone(),
        }
    }
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
#[archive(check_bytes)]
pub struct AppIdView {
    pub handle: u64,
    pub name: String,
}

impl From<&document::tables::AppId> for AppIdView {
    fn from(app_id: &document::tables::AppId) -> Self {
        Self {
            handle: app_id.handle.value(),
            name: app_id.name.clone(),
        }
    }
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
#[archive(check_bytes)]
pub struct EntityView {
    pub handle: u64,
    pub kind: u8,
    pub layer_name: String,
    pub point: Option<PointView>,
}

impl From<&EntityType> for EntityView {
    fn from(entity: &EntityType) -> Self {
        let handle = entity.common().handle.value();
        let kind = ReaderEntityKind::from_entity(entity).to_u8();
        let layer_name = entity.common().layer.clone();
        let point = match entity {
            EntityType::Point(p) => Some(PointView {
                x: p.location.x,
                y: p.location.y,
                z: p.location.z,
            }),
            _ => None,
        };
        Self {
            handle,
            kind,
            layer_name,
            point,
        }
    }
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone, Copy)]
#[archive(check_bytes)]
pub struct PointView {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl ReaderEntityKind {
    /// Convert the simplified kind to a stable `u8` for the shared format.
    pub fn to_u8(self) -> u8 {
        match self {
            ReaderEntityKind::Point => 1,
            ReaderEntityKind::Line => 2,
            ReaderEntityKind::Circle => 3,
            ReaderEntityKind::Arc => 4,
            ReaderEntityKind::Polyline => 5,
            ReaderEntityKind::Text => 6,
            ReaderEntityKind::Other => 0,
        }
    }

    /// Decode a stable `u8` back to the simplified kind.
    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => ReaderEntityKind::Point,
            2 => ReaderEntityKind::Line,
            3 => ReaderEntityKind::Circle,
            4 => ReaderEntityKind::Arc,
            5 => ReaderEntityKind::Polyline,
            6 => ReaderEntityKind::Text,
            _ => ReaderEntityKind::Other,
        }
    }
}

// ── V4 full-entity document view ────────────────────────────────────────────

/// Serializable V4 document view. The outer structure is rkyv; each entity's
/// `data` is a bincode-encoded `document::EntityType` so that the plugin can
/// reconstruct the full typed entity without relying on document's own rkyv
/// support.
#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
#[archive(check_bytes)]
pub struct DocumentViewDataV4 {
    pub layers: Vec<LayerView>,
    pub app_ids: Vec<AppIdView>,
    pub entities: Vec<EntityViewV4>,
}

impl From<&Document> for DocumentViewDataV4 {
    fn from(doc: &Document) -> Self {
        // ATTRIB records live inside their owning INSERT in Document rather
        // than in the flat entity index. Flatten them into the plugin snapshot
        // as addressable entities while keeping the INSERT's canonical nested
        // copy intact for rendering and file serialization.
        let attributes: Vec<EntityType> = doc
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(insert) => Some(&insert.attributes),
                _ => None,
            })
            .flatten()
            .map(|attribute| EntityType::AttributeEntity(Box::new(attribute.clone())))
            .collect();
        let all: Vec<&EntityType> = doc.entities().chain(&attributes).collect();
        let entities = encode_entities(&all);
        Self {
            layers: doc.layers.iter().map(LayerView::from).collect(),
            app_ids: doc.app_ids.iter().map(AppIdView::from).collect(),
            entities,
        }
    }
}

impl SnapshotData for DocumentViewDataV4 {
    type Archived = ArchivedDocumentViewDataV4;

    fn to_rkyv_bytes(&self) -> io::Result<Vec<u8>> {
        rkyv_bytes(self)
    }

    fn check_rkyv_bytes(bytes: &[u8]) -> Option<&Self::Archived> {
        check_archived_root::<Self>(bytes).ok()
    }
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone)]
#[archive(check_bytes)]
pub struct EntityViewV4 {
    pub handle: u64,
    // Copied in one piece: without it every byte is a write of its own.
    #[with(rkyv::with::CopyOptimize)]
    pub data: Vec<u8>,
}

/// Fewer entities than this per thread are not worth starting one.
const ENTITIES_PER_THREAD: usize = 4096;

/// The views of `entities`, in their order. The host builds them on its window
/// thread, so a large drawing is divided over the processors.
fn encode_entities(entities: &[&EntityType]) -> Vec<EntityViewV4> {
    let encode = |part: &[&EntityType]| -> Vec<EntityViewV4> {
        part.iter().map(|entity| EntityViewV4::from(*entity)).collect()
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let part = entities.len().div_ceil(threads).max(ENTITIES_PER_THREAD);
    if entities.len() <= part {
        return encode(entities);
    }
    std::thread::scope(|scope| {
        let parts: Vec<_> = entities
            .chunks(part)
            .map(|part| scope.spawn(move || encode(part)))
            .collect();
        parts
            .into_iter()
            .flat_map(|part| part.join().expect("encoding an entity panicked"))
            .collect()
    })
}

impl From<&EntityType> for EntityViewV4 {
    fn from(entity: &EntityType) -> Self {
        let handle = entity.common().handle.value();
        let data = bincode::serialize(entity).unwrap_or_default();
        Self { handle, data }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{DocumentReader, ReaderEntityKind};
    use document::entities::Point;
    use document::tables::Layer;
    use document::{Document, EntityType};

    fn unique_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "ocs_shm_{}_{}_{}",
            std::process::id(),
            name,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ))
    }

    fn sample_doc() -> Document {
        let mut doc = Document::new();
        doc.layers.add(Layer::new("SURVEY")).unwrap();
        let mut point = Point::from_coords(10.0, 20.0, 5.0);
        point.common.layer = "SURVEY".to_string();
        doc.add_entity(EntityType::Point(point)).unwrap();
        doc
    }

    // NTFS allocates a file grown with set_len (it is sparse on Linux and
    // macOS), and 64 GiB fills the CI runner's disk.
    #[test]
    #[cfg_attr(windows, ignore = "allocates the whole oversized file on NTFS")]
    fn reader_rejects_oversized_snapshot() {
        let path = unique_path("oversized.bin");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.set_len(MAX_SNAPSHOT_SIZE as u64 + 1).unwrap();

        let error = match SharedDocumentReader::<DocumentViewData>::open(&path) {
            Ok(_) => panic!("oversized snapshot was mapped"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        drop(file);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reader_rejects_snapshot_without_control_region() {
        let path = unique_path("undersized.bin");
        std::fs::write(&path, vec![0; CONTROL_SIZE - 1]).unwrap();

        let error = match SharedDocumentReader::<DocumentViewData>::open(&path) {
            Ok(_) => panic!("undersized snapshot was mapped"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn store_rejects_oversized_mapping() {
        let error = match DocumentSnapshotStore::<DocumentViewData>::new(0, MAX_SNAPSHOT_SIZE) {
            Ok(_) => panic!("oversized snapshot store was mapped"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn shared_document_reader_roundtrip() {
        let doc = sample_doc();
        let mut store = DocumentSnapshotStore::<DocumentViewData>::new(0, 1024 * 1024).unwrap();
        store.publish(&(&doc).into()).unwrap();

        let reader = SharedDocumentReader::<DocumentViewData>::open(store.path()).unwrap();
        assert_eq!(reader.entity_count(), 1);

        let mut seen = Vec::new();
        reader.for_each_entity(&mut |e| {
            seen.push((e.kind, e.layer_name.to_string(), e.point, e.handle));
        });
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, ReaderEntityKind::Point);
        assert_eq!(seen[0].1, "SURVEY");
        assert_eq!(
            seen[0].2,
            Some(ReaderPoint {
                x: 10.0,
                y: 20.0,
                z: 5.0
            })
        );
        assert!(
            seen[0].3.is_valid(),
            "reader entity should expose a valid handle"
        );
    }

    #[test]
    fn shared_document_reader_updates_after_publish() {
        let doc = sample_doc();
        let mut store = DocumentSnapshotStore::<DocumentViewData>::new(0, 1024 * 1024).unwrap();
        store.publish(&(&doc).into()).unwrap();

        let reader = SharedDocumentReader::<DocumentViewData>::open(store.path()).unwrap();
        assert_eq!(reader.entity_count(), 1);

        let mut doc2 = doc;
        let mut point2 = Point::from_coords(1.0, 2.0, 3.0);
        point2.common.layer = "SURVEY".to_string();
        doc2.add_entity(EntityType::Point(point2)).unwrap();
        store.publish(&(&doc2).into()).unwrap();

        assert_eq!(reader.entity_count(), 2);
    }

    #[test]
    fn layer_name_lookup_by_handle() {
        let doc = sample_doc();
        let mut store = DocumentSnapshotStore::<DocumentViewData>::new(0, 1024 * 1024).unwrap();
        store.publish(&(&doc).into()).unwrap();

        let survey = doc.layers.iter().find(|l| l.name == "SURVEY").unwrap();
        let reader = SharedDocumentReader::<DocumentViewData>::open(store.path()).unwrap();
        assert_eq!(reader.layer_name(survey.handle), Some("SURVEY"));
    }

    #[test]
    fn v4_document_view_roundtrip() {
        let doc = sample_doc();
        let mut store = DocumentSnapshotStore::<DocumentViewDataV4>::new(7, 1024 * 1024).unwrap();
        let view: DocumentViewDataV4 = (&doc).into();
        store.publish(&view).unwrap();

        let reader = SharedDocumentReader::<DocumentViewDataV4>::open(store.path()).unwrap();
        assert_eq!(reader.archived().map(|d| d.entities.len()).unwrap_or(0), 1);

        let archived = reader.archived().unwrap();
        let entity = &archived.entities[0];
        assert_eq!(
            entity.handle,
            doc.entities().next().unwrap().common().handle.value()
        );
        let decoded: EntityType = bincode::deserialize(&entity.data).expect("bincode decode");
        assert!(matches!(decoded, EntityType::Point(_)));
    }

    /// The view as plugins built against earlier hosts declare it.
    #[derive(Archive, Serialize)]
    struct ViewWrittenPerByte {
        layers: Vec<LayerView>,
        app_ids: Vec<AppIdView>,
        entities: Vec<EntityWrittenPerByte>,
    }

    #[derive(Archive, Serialize)]
    struct EntityWrittenPerByte {
        handle: u64,
        data: Vec<u8>,
    }

    #[test]
    fn a_large_v4_view_keeps_its_order_and_the_bytes_plugins_read() {
        let mut doc = sample_doc();
        for i in 0..3 * ENTITIES_PER_THREAD {
            let place = document::types::Vector3::new(i as f64, 0.0, 0.0);
            let mut insert = document::entities::Insert::new("TREE", place);
            if i % 1000 == 0 {
                let mut attribute =
                    document::entities::AttributeEntity::new(format!("HEIGHT{i}"), "6 m".into());
                attribute.common.handle = doc.allocate_handle();
                insert.attributes.push(attribute);
            }
            doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        }
        let mut entities: Vec<EntityType> = doc.entities().cloned().collect();
        for entity in doc.entities() {
            if let EntityType::Insert(insert) = entity {
                let attributes = insert.attributes.iter().cloned();
                entities.extend(attributes.map(|v| EntityType::AttributeEntity(Box::new(v))));
            }
        }
        let expected = ViewWrittenPerByte {
            layers: doc.layers.iter().map(LayerView::from).collect(),
            app_ids: doc.app_ids.iter().map(AppIdView::from).collect(),
            entities: entities
                .iter()
                .map(|entity| EntityWrittenPerByte {
                    handle: entity.common().handle.value(),
                    data: bincode::serialize(entity).unwrap(),
                })
                .collect(),
        };
        let expected = rkyv::to_bytes::<_, 256>(&expected).unwrap().into_vec();

        let view = DocumentViewDataV4::from(&doc).to_rkyv_bytes().unwrap();

        assert!(view == expected, "the shared view differs from the one plugins read");
    }

    #[test]
    fn shared_document_reader_isolated_from_post_refresh_mmap_mutation() {
        let doc = sample_doc();
        let mut store = DocumentSnapshotStore::<DocumentViewData>::new(0, 1024 * 1024).unwrap();
        store.publish(&(&doc).into()).unwrap();

        let reader = SharedDocumentReader::<DocumentViewData>::open(store.path()).unwrap();
        let first_count = reader.archived().unwrap().entities.len();
        assert_eq!(first_count, 1);

        // Corrupt the shared control page and both data segments directly in the
        // backing mapping; the reader's private snapshot copy remains valid.
        let path = store.path().to_path_buf();
        {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .unwrap();
            // SAFETY: the test's own file, which nothing shortens.
            let mut writer_map = unsafe { MmapOptions::new().map_mut(&file).unwrap() };
            for byte in writer_map.iter_mut() {
                *byte = 0xAA;
            }
            writer_map.flush().unwrap();
        }
        assert_eq!(reader.archived().unwrap().entities.len(), 1);
        assert_eq!(reader.entity_count(), 1);
    }

    #[test]
    fn shared_document_reader_concurrent_publish_stress() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };

        let mut store = DocumentSnapshotStore::<DocumentViewData>::new(1, 256 * 1024).unwrap();
        let mut doc = sample_doc();
        store.publish(&(&doc).into()).unwrap();

        let path = store.path().to_path_buf();
        let done = Arc::new(AtomicBool::new(false));
        let done_reader = Arc::clone(&done);

        let reader_thread = std::thread::spawn(move || {
            let mut reader = SharedDocumentReader::<DocumentViewData>::open(&path).unwrap();
            let mut max_seen = 0usize;
            // Sample at least once: the host may publish all 80 versions and
            // set `done` before this thread reaches the loop (the open/refresh
            // itself latches a snapshot), so a pre-test `while !done` could
            // finish with zero observations.
            loop {
                if reader.has_new_version() {
                    reader.refresh();
                }
                if let Some(arch) = reader.archived() {
                    let count = arch.entities.len();
                    assert!(
                        count >= max_seen,
                        "entity count regressed: {count} < {max_seen}"
                    );
                    max_seen = count;
                }
                assert!(reader.entity_count() >= max_seen);
                if done_reader.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::yield_now();
            }
            max_seen
        });

        for i in 0..80 {
            let mut p = Point::from_coords(i as f64, 0.0, 0.0);
            p.common.layer = "SURVEY".to_string();
            doc.add_entity(EntityType::Point(p)).unwrap();
            store.publish(&(&doc).into()).unwrap();
        }
        done.store(true, Ordering::Relaxed);
        let max_seen = reader_thread.join().expect("reader thread panicked");
        assert!(max_seen >= 1);
    }
}
