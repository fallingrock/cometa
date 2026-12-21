//! Escritor de fichero en un hilo aparte con cola acotada: el hilo de vuelo nunca espera al disco.
//!
//! `send` no bloquea: con la cola llena descarta el bloque y lo cuenta. Al cerrar (o al
//! soltar el escritor, también en un pánico) se vacía la cola, con un plazo.

use std::io::{self, BufWriter, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Plazo para vaciar la cola al cerrar; pasado, el hilo termina solo sin bloquear a nadie.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

pub struct BgWriter {
    tx: Option<SyncSender<Vec<u8>>>,
    handle: Option<JoinHandle<()>>,
    dropped: Arc<AtomicU64>,
    failure: Arc<Mutex<Option<String>>>,
}

impl BgWriter {
    pub fn new<W: Write + Send + 'static>(sink: W, capacity: usize) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(capacity.max(1));
        let failure = Arc::new(Mutex::new(None));
        let thread_failure = failure.clone();
        let handle = std::thread::Builder::new()
            .name("cometa-bgwriter".into())
            .spawn(move || {
                let mut out = BufWriter::new(sink);
                while let Ok(first) = rx.recv() {
                    let mut result = out.write_all(&first);
                    while result.is_ok() {
                        match rx.try_recv() {
                            Ok(block) => result = out.write_all(&block),
                            Err(_) => break,
                        }
                    }
                    // Flush once the queue is empty: rows reach disk without a syscall per row.
                    if result.is_ok() {
                        result = out.flush();
                    }
                    if let Err(e) = result {
                        *crate::sync::lock(&thread_failure) = Some(e.to_string());
                        break;
                    }
                }
                let _ = out.flush();
            })
            .ok();
        Self {
            tx: Some(tx),
            handle,
            dropped: Arc::new(AtomicU64::new(0)),
            failure,
        }
    }

    /// Encola un bloque sin esperar. Error si el hilo escritor ya falló o no existe.
    pub fn send(&self, block: Vec<u8>) -> io::Result<()> {
        if let Some(e) = crate::sync::lock(&self.failure).clone() {
            return Err(io::Error::other(e));
        }
        match self.tx.as_ref().map(|tx| tx.try_send(block)) {
            Some(Ok(())) => Ok(()),
            Some(Err(TrySendError::Full(_))) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            _ => Err(io::Error::other("background writer is not running")),
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    fn finish(&mut self) {
        self.tx.take();
        if let Some(handle) = self.handle.take() {
            let deadline = Instant::now() + CLOSE_WAIT;
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }

    pub fn close(&mut self) {
        self.finish();
    }
}

impl Drop for BgWriter {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sink that sleeps on every write, like a stalled disk.
    struct Slow(Arc<Mutex<Vec<u8>>>, Duration);
    impl Write for Slow {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            std::thread::sleep(self.1);
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn slow_disk_never_blocks_the_sender_and_close_keeps_every_line() {
        let data = Arc::new(Mutex::new(Vec::new()));
        let mut w = BgWriter::new(Slow(data.clone(), Duration::from_millis(100)), 64);
        let t0 = Instant::now();
        for i in 0..10 {
            w.send(format!("{i}\n").into_bytes()).unwrap();
        }
        assert!(
            t0.elapsed() < Duration::from_millis(50),
            "send must not wait"
        );
        w.close();
        let text = String::from_utf8(data.lock().unwrap().clone()).unwrap();
        assert_eq!(text, "0\n1\n2\n3\n4\n5\n6\n7\n8\n9\n");
    }

    #[test]
    fn full_queue_drops_and_counts_instead_of_blocking() {
        let data = Arc::new(Mutex::new(Vec::new()));
        let w = BgWriter::new(Slow(data, Duration::from_millis(300)), 2);
        let t0 = Instant::now();
        for _ in 0..20 {
            w.send(vec![b'x']).unwrap();
        }
        assert!(t0.elapsed() < Duration::from_millis(100));
        assert!(w.dropped() > 0);
    }

    #[test]
    fn dropping_the_writer_flushes_pending_blocks() {
        let data = Arc::new(Mutex::new(Vec::new()));
        {
            let w = BgWriter::new(Slow(data.clone(), Duration::from_millis(20)), 16);
            w.send(b"a".to_vec()).unwrap();
            w.send(b"b".to_vec()).unwrap();
        }
        assert_eq!(*data.lock().unwrap(), b"ab".to_vec());
    }

    #[test]
    fn write_failure_surfaces_on_a_later_send() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("disk full"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::other("disk full"))
            }
        }
        let w = BgWriter::new(Broken, 4);
        w.send(vec![1]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while w.send(vec![1]).is_ok() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(w
            .send(vec![1])
            .unwrap_err()
            .to_string()
            .contains("disk full"));
    }
}
