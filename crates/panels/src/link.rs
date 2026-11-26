//! Shared plumbing for the serial screen drivers, plus `Sim`: a fake port that
//! records every byte a driver sends, so tests can compare the stream with
//! fixtures worked out from turing-smart-screen-python (no hardware needed).

use anyhow::{anyhow, Result};
use serialport::{ClearBuffer, FlowControl, SerialPort};
use std::io::{Read, Write};
use std::time::Duration;

/// Long bitmap writes under RTS/CTS flow control can take seconds.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// What a driver talks to: a COM port, or `Sim` in tests.
pub(crate) trait Link: Send {
    fn send(&mut self, data: &[u8]) -> Result<()>;
    /// Read until `buf` is full or nothing arrives for `timeout` (pyserial `read(n)`); returns the count.
    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> usize;
    fn clear_input(&mut self);
}

impl Link for Box<dyn SerialPort> {
    fn send(&mut self, data: &[u8]) -> Result<()> {
        self.write_all(data)?;
        Ok(())
    }
    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> usize {
        self.set_timeout(timeout).ok();
        let mut got = 0;
        while got < buf.len() {
            match self.read(&mut buf[got..]) {
                Ok(0) | Err(_) => break, // timeout = no (more) answer
                Ok(n) => got += n,
            }
        }
        self.set_timeout(WRITE_TIMEOUT).ok();
        got
    }
    fn clear_input(&mut self) {
        self.clear(ClearBuffer::Input).ok();
    }
}

/// Open a screen's COM port like upstream `LcdComm.openSerial`: 115200 8N1, RTS/CTS.
pub(crate) fn open_serial(port: &str) -> Result<Box<dyn SerialPort>> {
    serialport::new(port, 115_200)
        .flow_control(FlowControl::Hardware)
        .timeout(WRITE_TIMEOUT)
        .open()
        .map_err(|e| {
            anyhow!(
                "cannot open {port}: {e}. Another app probably holds the screen: \
                 turn off AIDA64's LCD output (Preferences > LCD), close InfoPanel / the vendor app, then retry"
            )
        })
}

/// Check a `Panel::draw` frame; Ok(false) = empty or out-of-screen rect (nothing to send).
pub(crate) fn check_frame(rgba: &[u8], width: u32, d: &panelforge_core::Rect, (pw, ph): (u32, u32)) -> Result<bool> {
    if width != pw || rgba.len() as u32 != pw * ph * 4 {
        anyhow::bail!("frame is {}x{} but the screen is {pw}x{ph}", width, rgba.len() as u32 / 4 / width.max(1));
    }
    Ok(d.w > 0 && d.h > 0 && d.x + d.w <= pw && d.y + d.h <= ph)
}

#[cfg(test)]
pub(crate) use sim::Sim;

#[cfg(test)]
mod sim {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct State {
        sent: Vec<u8>,
        replies: VecDeque<Vec<u8>>,
    }

    /// Recording fake port. Clone it, hand one copy to the driver, read `sent()` from the other.
    #[derive(Clone, Default)]
    pub(crate) struct Sim(Arc<Mutex<State>>);

    impl Sim {
        /// `replies`: what the screen answers, one entry per `recv` call (missing = timeout).
        pub fn new(replies: &[&[u8]]) -> Self {
            let s = Self::default();
            s.0.lock().unwrap().replies = replies.iter().map(|r| r.to_vec()).collect();
            s
        }
        pub fn link(&self) -> Box<dyn Link> {
            Box::new(self.clone())
        }
        /// Everything sent so far; clears the record.
        pub fn take(&self) -> Vec<u8> {
            std::mem::take(&mut self.0.lock().unwrap().sent)
        }
    }

    impl Link for Sim {
        fn send(&mut self, data: &[u8]) -> Result<()> {
            self.0.lock().unwrap().sent.extend_from_slice(data);
            Ok(())
        }
        fn recv(&mut self, buf: &mut [u8], _timeout: Duration) -> usize {
            let Some(r) = self.0.lock().unwrap().replies.pop_front() else { return 0 };
            let n = r.len().min(buf.len());
            buf[..n].copy_from_slice(&r[..n]);
            n
        }
        fn clear_input(&mut self) {}
    }
}
