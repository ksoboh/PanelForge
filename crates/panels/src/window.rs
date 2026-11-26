//! Desktop window "panel" (any monitor), via minifb on its own thread so the
//! window stays responsive between frames.

use anyhow::{anyhow, Result};
use panelforge_core::{Panel, Rect};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender, TryRecvError};
use std::sync::Arc;

/// Returned by `draw` once the user closed the window (or pressed Esc).
#[derive(Debug)]
pub struct Closed;
impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("window closed")
    }
}
impl std::error::Error for Closed {}

pub struct WindowPanel {
    size: (u32, u32),
    tx: Sender<Vec<u32>>,
    closed: Arc<AtomicBool>,
    buf: Vec<u32>,
}

impl WindowPanel {
    pub fn open(title: &str, width: u32, height: u32) -> Result<Self> {
        let (tx, rx) = mpsc::channel::<Vec<u32>>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let closed = Arc::new(AtomicBool::new(false));
        let closed2 = closed.clone();
        let title = title.to_string();
        let (w, h) = (width as usize, height as usize);
        std::thread::spawn(move || {
            let mut win = match minifb::Window::new(&title, w, h, minifb::WindowOptions::default()) {
                Ok(win) => win,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            let _ = ready_tx.send(Ok(()));
            win.set_target_fps(30);
            let mut frame = vec![0u32; w * h];
            while win.is_open() && !win.is_key_down(minifb::Key::Escape) {
                loop {
                    match rx.try_recv() {
                        Ok(f) => frame = f,
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return, // panel dropped
                    }
                }
                if win.update_with_buffer(&frame, w, h).is_err() {
                    break;
                }
            }
            closed2.store(true, Ordering::SeqCst);
        });
        ready_rx.recv().map_err(|_| anyhow!("window thread died"))?.map_err(|e| anyhow!("cannot open window: {e}"))?;
        Ok(Self { size: (width, height), tx, closed, buf: vec![0; w * h] })
    }
}

impl Panel for WindowPanel {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn draw(&mut self, rgba: &[u8], width: u32, d: Rect) -> Result<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(Closed.into());
        }
        let (pw, ph) = self.size;
        if width != pw || rgba.len() as u32 != pw * ph * 4 {
            anyhow::bail!("frame size doesn't match the window");
        }
        for y in d.y..(d.y + d.h).min(ph) {
            for x in d.x..(d.x + d.w).min(pw) {
                let i = (y * pw + x) as usize;
                let p = &rgba[i * 4..i * 4 + 4];
                self.buf[i] = (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
            }
        }
        self.tx.send(self.buf.clone()).map_err(|_| Closed)?;
        Ok(())
    }

    fn set_brightness(&mut self, _percent: u8) -> Result<()> {
        Ok(())
    }
}
