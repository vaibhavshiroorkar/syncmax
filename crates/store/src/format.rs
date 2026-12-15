//! The cloud format, version 1: what sealed objects hold. Prost derive
//! macros, as in the engine's wire format; the tags below are the format
//! and must not change within version 1. Log entries reuse the engine's
//! `WireEntry`: a full list (`list_inline`) or a splice against the same
//! device's earlier state for `base_path`.

use prost::Message;
use syncmax_engine::wire::WireEntry;

/// One log segment, or a snapshot of a device's whole state (`snapshot`).
#[derive(Clone, PartialEq, Message)]
pub struct Segment {
    #[prost(bytes = "vec", tag = "1")]
    pub folder: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub device: Vec<u8>,
    /// Segment number, from 1. A snapshot carries the last number it covers.
    #[prost(uint64, tag = "3")]
    pub n: u64,
    /// Hash of segment n - 1 (zeros for the first). For a snapshot: the
    /// hash of segment n, the point in the chain it stands for.
    #[prost(bytes = "vec", tag = "4")]
    pub prev: Vec<u8>,
    /// The engine index this device's entries count in, and how far.
    #[prost(uint64, tag = "5")]
    pub index_id: u64,
    #[prost(uint64, tag = "6")]
    pub upto: u64,
    /// Writer's clock, ns since 1970.
    #[prost(int64, tag = "7")]
    pub written_at: i64,
    #[prost(message, repeated, tag = "8")]
    pub packs: Vec<PackRec>,
    #[prost(message, repeated, tag = "9")]
    pub entries: Vec<WireEntry>,
    #[prost(bool, tag = "10")]
    pub snapshot: bool,
}

/// A pack and the chunks in it.
#[derive(Clone, PartialEq, Message)]
pub struct PackRec {
    #[prost(bytes = "vec", tag = "1")]
    pub id: Vec<u8>,
    #[prost(uint64, tag = "2")]
    pub size: u64,
    #[prost(message, repeated, tag = "3")]
    pub chunks: Vec<PackChunk>,
}

#[derive(Clone, PartialEq, Message)]
pub struct PackChunk {
    #[prost(bytes = "vec", tag = "1")]
    pub id: Vec<u8>,
    /// Where the sealed chunk starts in the pack, and its sealed length.
    #[prost(uint64, tag = "2")]
    pub off: u64,
    #[prost(uint32, tag = "3")]
    pub len: u32,
}

/// The sealed index at the end of every pack, so a pack describes itself
/// even if every log were lost.
#[derive(Clone, PartialEq, Message)]
pub struct PackIndex {
    #[prost(message, repeated, tag = "1")]
    pub chunks: Vec<PackChunk>,
}

/// One device's GC condemnations (D18 G3): packs it plans to delete.
#[derive(Clone, PartialEq, Message)]
pub struct CondRecord {
    #[prost(bytes = "vec", tag = "1")]
    pub runner: Vec<u8>,
    #[prost(int64, tag = "2")]
    pub written_at: i64,
    #[prost(message, repeated, tag = "3")]
    pub items: Vec<Condemned>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Condemned {
    #[prost(bytes = "vec", tag = "1")]
    pub pack: Vec<u8>,
    #[prost(int64, tag = "2")]
    pub since: i64,
}

/// An advisory GC lease (D18).
#[derive(Clone, PartialEq, Message)]
pub struct Lease {
    #[prost(bytes = "vec", tag = "1")]
    pub device: Vec<u8>,
    #[prost(int64, tag = "2")]
    pub expires: i64,
}
