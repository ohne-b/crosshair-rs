use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use crosshair_core::protocol::MAX_FRAME_BYTES;
use serde::{Serialize, de::DeserializeOwned};

use crate::pipe::Pipe;

const FRAME_DEADLINE: Duration = Duration::from_secs(15);

impl Pipe {
    pub fn read_message<T: DeserializeOwned>(&self) -> Result<T> {
        // Idle reads sleep indefinitely; the deadline begins with the first byte.
        let mut header = [0; 4];
        let count = self.read(&mut header, None)?;
        ensure!(count != 0, "The engine connection closed");
        let deadline = Instant::now() + FRAME_DEADLINE;
        self.read_exact(&mut header[count..], deadline)?;
        let length = u32::from_le_bytes(header) as usize;
        ensure!(
            length > 0 && length <= MAX_FRAME_BYTES,
            "Invalid control frame length"
        );
        let mut bytes = vec![0; length];
        self.read_exact(&mut bytes, deadline)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn write_message(&self, message: &impl Serialize) -> Result<()> {
        let bytes = serde_json::to_vec(message)?;
        ensure!(
            bytes.len() <= MAX_FRAME_BYTES,
            "Control frame exceeds the limit"
        );
        let deadline = Instant::now() + FRAME_DEADLINE;
        self.write_all(&(bytes.len() as u32).to_le_bytes(), deadline)?;
        self.write_all(&bytes, deadline)
    }

    pub fn read_exact(&self, mut buffer: &mut [u8], deadline: Instant) -> Result<()> {
        while !buffer.is_empty() {
            let count = self.read(buffer, Some(deadline))?;
            ensure!(count > 0, "Incomplete pipe frame");
            buffer = &mut buffer[count..];
        }
        Ok(())
    }

    pub fn write_all(&self, mut buffer: &[u8], deadline: Instant) -> Result<()> {
        while !buffer.is_empty() {
            let count = self.write(buffer, deadline)?;
            ensure!(count > 0, "Pipe write made no progress");
            buffer = &buffer[count..];
        }
        Ok(())
    }
}
