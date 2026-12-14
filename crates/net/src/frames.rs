use iroh::endpoint::{RecvStream, SendStream};

use crate::{Error, Result};

/// Largest frame either side accepts. A chunk answer holds at most 32
/// chunks of up to 128 KiB (engine, fetch), about 4 MiB.
pub const MAX_FRAME: usize = 16 << 20;

pub struct FrameWriter(SendStream);

impl FrameWriter {
    pub(crate) fn new(s: SendStream) -> Self {
        Self(s)
    }

    pub async fn send(&mut self, frame: &[u8]) -> Result<()> {
        if frame.len() > MAX_FRAME {
            return Err(Error::FrameTooBig(frame.len(), MAX_FRAME));
        }
        let len = (frame.len() as u32).to_le_bytes();
        self.0
            .write_all(&len)
            .await
            .map_err(|e| Error::Stream(e.to_string()))?;
        self.0
            .write_all(frame)
            .await
            .map_err(|e| Error::Stream(e.to_string()))
    }

    /// Tell the peer nothing more will come.
    pub fn finish(&mut self) -> Result<()> {
        self.0.finish().map_err(|e| Error::Stream(e.to_string()))
    }
}

pub struct FrameReader(RecvStream);

impl FrameReader {
    pub(crate) fn new(s: RecvStream) -> Self {
        Self(s)
    }

    pub async fn recv(&mut self) -> Result<Option<Vec<u8>>> {
        self.recv_max(MAX_FRAME).await
    }

    /// The next frame if it is at most `max` bytes; an error if larger, so
    /// an unauthenticated peer cannot make us allocate much. None when the
    /// peer finished the stream between frames.
    pub async fn recv_max(&mut self, max: usize) -> Result<Option<Vec<u8>>> {
        let mut len = [0u8; 4];
        let mut got = 0;
        while got < 4 {
            match self
                .0
                .read(&mut len[got..])
                .await
                .map_err(|e| Error::Stream(e.to_string()))?
            {
                Some(n) => got += n,
                None if got == 0 => return Ok(None),
                None => return Err(Error::Stream("stream ended inside a frame header".into())),
            }
        }
        let n = u32::from_le_bytes(len) as usize;
        if n > max {
            return Err(Error::FrameTooBig(n, max));
        }
        let mut buf = vec![0; n];
        self.0
            .read_exact(&mut buf)
            .await
            .map_err(|e| Error::Stream(e.to_string()))?;
        Ok(Some(buf))
    }
}
