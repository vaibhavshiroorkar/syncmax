//! Wire messages between two devices about one folder (ARCHITECTURE,
//! Network: Protocol Buffers through prost). Written with prost's derive
//! macros, so there is no `.proto` build step; the tags below are the
//! format and must not change within protocol version 1.

use prost::Message;
use syncmax_types::{ChunkId, ChunkRef, DeviceId, Entry, VersionVector};

pub const PROTOCOL: u32 = 1;

/// Lists with more entries than this travel in pages on request.
pub const INLINE_LIST_MAX: usize = 1024;

#[derive(Clone, PartialEq, Message)]
pub struct Frame {
    #[prost(oneof = "Kind", tags = "1, 2, 3, 4, 5, 6, 7, 8")]
    pub kind: Option<Kind>,
}

#[derive(Clone, PartialEq, prost::Oneof)]
pub enum Kind {
    #[prost(message, tag = "1")]
    Hello(Hello),
    #[prost(message, tag = "2")]
    Index(IndexBatch),
    #[prost(message, tag = "3")]
    GetList(GetList),
    #[prost(message, tag = "4")]
    List(ListPart),
    #[prost(message, tag = "5")]
    GetChunks(GetChunks),
    #[prost(message, tag = "6")]
    Chunks(Chunks),
    /// Only to a peer whose hello says it answers (`answers_held`): an
    /// older one drops the link on a frame it does not know.
    #[prost(message, tag = "7")]
    AskHeld(AskHeld),
    #[prost(message, tag = "8")]
    Held(Held),
}

/// First frame each way: "send me your changes after `since`".
#[derive(Clone, PartialEq, Message)]
pub struct Hello {
    #[prost(bytes = "vec", tag = "1")]
    pub folder: Vec<u8>,
    #[prost(uint32, tag = "2")]
    pub protocol: u32,
    /// Sender's own index id.
    #[prost(uint64, tag = "3")]
    pub index_id: u64,
    /// The receiver's index id that `since` counts in. If the receiver's
    /// index changed since, it starts again from zero.
    #[prost(uint64, tag = "4")]
    pub since_index_id: u64,
    #[prost(uint64, tag = "5")]
    pub since: u64,
    /// The sender answers [`AskHeld`] (D47, from 0.2.17).
    #[prost(bool, tag = "6")]
    pub answers_held: bool,
}

/// "Do you hold these bytes at these paths, and mean to keep them?" Asked
/// before the sender drops its own copies (D47).
#[derive(Clone, PartialEq, Message)]
pub struct AskHeld {
    #[prost(uint64, tag = "1")]
    pub id: u64,
    #[prost(message, repeated, tag = "2")]
    pub files: Vec<HeldFile>,
}

#[derive(Clone, PartialEq, Message)]
pub struct HeldFile {
    #[prost(string, tag = "1")]
    pub path: String,
    #[prost(bytes = "vec", tag = "2")]
    pub list_hash: Vec<u8>,
    #[prost(message, repeated, tag = "3")]
    pub version: Vec<Counter>,
}

/// One answer per file asked about, in the same order.
#[derive(Clone, PartialEq, Message)]
pub struct Held {
    #[prost(uint64, tag = "1")]
    pub id: u64,
    #[prost(bool, repeated, tag = "2")]
    pub held: Vec<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub struct IndexBatch {
    #[prost(message, repeated, tag = "1")]
    pub entries: Vec<WireEntry>,
    /// Sender's sequence this batch brings the receiver up to.
    #[prost(uint64, tag = "2")]
    pub upto: u64,
}

#[derive(Clone, PartialEq, Message)]
pub struct Counter {
    #[prost(bytes = "vec", tag = "1")]
    pub device: Vec<u8>,
    #[prost(uint64, tag = "2")]
    pub value: u64,
}

#[derive(Clone, PartialEq, Message)]
pub struct WireChunk {
    #[prost(bytes = "vec", tag = "1")]
    pub id: Vec<u8>,
    #[prost(uint32, tag = "2")]
    pub len: u32,
}

/// One version of one path. Its chunk list comes one of three ways: inline
/// in full (`list_inline`), as a splice against a base the receiver may hold
/// (`base_path` set; `chunks` are the added entries), or not at all, when
/// the receiver asks with `GetList`.
#[derive(Clone, PartialEq, Message)]
pub struct WireEntry {
    #[prost(string, tag = "1")]
    pub path: String,
    #[prost(uint64, tag = "2")]
    pub size: u64,
    #[prost(int64, tag = "3")]
    pub mtime: i64,
    #[prost(message, repeated, tag = "4")]
    pub version: Vec<Counter>,
    #[prost(bool, tag = "5")]
    pub deleted: bool,
    #[prost(bytes = "vec", tag = "6")]
    pub origin: Vec<u8>,
    #[prost(bytes = "vec", tag = "7")]
    pub list_hash: Vec<u8>,
    #[prost(uint32, tag = "8")]
    pub chunk_count: u32,
    #[prost(message, repeated, tag = "9")]
    pub chunks: Vec<WireChunk>,
    #[prost(bool, tag = "10")]
    pub list_inline: bool,
    #[prost(string, optional, tag = "11")]
    pub base_path: Option<String>,
    #[prost(bytes = "vec", tag = "12")]
    pub base_hash: Vec<u8>,
    #[prost(uint32, tag = "13")]
    pub sp_start: u32,
    #[prost(uint32, tag = "14")]
    pub sp_removed: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct GetList {
    #[prost(string, tag = "1")]
    pub path: String,
    #[prost(bytes = "vec", tag = "2")]
    pub list_hash: Vec<u8>,
}

/// A page of a chunk list. `missing` means the sender no longer has it.
#[derive(Clone, PartialEq, Message)]
pub struct ListPart {
    #[prost(string, tag = "1")]
    pub path: String,
    #[prost(bytes = "vec", tag = "2")]
    pub list_hash: Vec<u8>,
    #[prost(message, repeated, tag = "3")]
    pub chunks: Vec<WireChunk>,
    #[prost(bool, tag = "4")]
    pub last: bool,
    #[prost(bool, tag = "5")]
    pub missing: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct GetChunks {
    #[prost(uint64, tag = "1")]
    pub req: u64,
    #[prost(bytes = "vec", repeated, tag = "2")]
    pub ids: Vec<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ChunkData {
    #[prost(bytes = "vec", tag = "1")]
    pub id: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub data: Vec<u8>,
    #[prost(bool, tag = "3")]
    pub missing: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct Chunks {
    #[prost(uint64, tag = "1")]
    pub req: u64,
    #[prost(message, repeated, tag = "2")]
    pub items: Vec<ChunkData>,
}

impl Frame {
    pub fn new(kind: Kind) -> Self {
        Self { kind: Some(kind) }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.encode_to_vec()
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, prost::DecodeError> {
        Self::decode(b)
    }
}

pub fn vv_to_wire(v: &VersionVector) -> Vec<Counter> {
    v.pairs()
        .iter()
        .map(|(d, c)| Counter {
            device: d.as_bytes().to_vec(),
            value: *c,
        })
        .collect()
}

pub fn chunks_to_wire(c: &[ChunkRef]) -> Vec<WireChunk> {
    c.iter()
        .map(|c| WireChunk {
            id: c.id.as_bytes().to_vec(),
            len: c.len,
        })
        .collect()
}

/// Errors in a peer's message. The connection is dropped on any of them.
#[derive(Debug, thiserror::Error)]
#[error("bad message from peer: {0}")]
pub struct BadMessage(pub String);

fn bad(what: &str) -> BadMessage {
    BadMessage(what.to_string())
}

pub fn hash32(b: &[u8], what: &str) -> Result<[u8; 32], BadMessage> {
    b.try_into().map_err(|_| bad(what))
}

pub fn chunks_from_wire(c: &[WireChunk]) -> Result<Vec<ChunkRef>, BadMessage> {
    c.iter()
        .map(|c| {
            Ok(ChunkRef {
                id: ChunkId(hash32(&c.id, "chunk id")?),
                len: c.len,
            })
        })
        .collect()
}

pub fn vv_from_wire(v: &[Counter]) -> Result<VersionVector, BadMessage> {
    let mut pairs = Vec::with_capacity(v.len());
    for c in v {
        pairs.push((DeviceId(hash32(&c.device, "device id")?), c.value));
    }
    Ok(VersionVector::from_pairs(pairs))
}

impl WireEntry {
    pub fn to_entry(&self) -> Result<Entry, BadMessage> {
        Ok(Entry {
            path: self.path.clone(),
            size: self.size,
            mtime: self.mtime,
            version: vv_from_wire(&self.version)?,
            deleted: self.deleted,
            origin: DeviceId(hash32(&self.origin, "origin")?),
            list_hash: hash32(&self.list_hash, "list hash")?,
            chunk_count: self.chunk_count,
        })
    }

    /// Entry fields only; the caller fills in the chunk list fields.
    pub fn from_entry(e: &Entry) -> Self {
        Self {
            path: e.path.clone(),
            size: e.size,
            mtime: e.mtime,
            version: vv_to_wire(&e.version),
            deleted: e.deleted,
            origin: e.origin.as_bytes().to_vec(),
            list_hash: e.list_hash.to_vec(),
            chunk_count: e.chunk_count,
            ..Default::default()
        }
    }
}
