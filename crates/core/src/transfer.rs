//! Cancellable transfers. No HTTP work takes place until a user starts a job.
use std::{
    future::Future,
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Duration,
};

#[derive(Default)]
pub struct Transfer {
    pub received: AtomicU64,
    pub total: AtomicU64,
    cancelled: AtomicBool,
    wake: tokio::sync::Notify,
}
pub const CANCELLED: &str = "Descarga cancelada";
pub const NETWORK: &str = "Sin conexión con el servidor. Vuelve a intentarlo.";
impl Transfer {
    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
        self.wake.notify_waiters();
    }
    pub fn check(&self) -> Result<(), String> {
        if self.cancelled.load(Relaxed) {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }
    pub fn progress(&self) -> (u64, u64) {
        (self.received.load(Relaxed), self.total.load(Relaxed))
    }
    /// Dropping the selected HTTP future aborts a blocked request, even before headers.
    pub async fn run<T>(&self, work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
        let signal = self.wake.notified();
        self.check()?;
        tokio::select! {
            biased;
            _ = signal => Err(CANCELLED.into()),
            r = work => r,
        }
    }
}

pub fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!(
            "Cometa/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/josete734/cometa)"
        ))
        .connect_timeout(Duration::from_secs(10))
        // No total timeout: a 223 MB model on a slow field link can take longer than
        // any fixed cap. A stalled read still fails after 35 s.
        .read_timeout(Duration::from_secs(35))
        .build()
        .map_err(|e| e.to_string())
}
pub async fn limited(res: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    tracked(res, max, &Transfer::default()).await
}
/// The same, telling how far it has got.
pub async fn tracked(
    mut res: reqwest::Response,
    max: usize,
    progress: &Transfer,
) -> Result<Vec<u8>, String> {
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status().as_u16()));
    }
    if res.content_length().is_some_and(|len| len > max as u64) {
        return Err("Respuesta demasiado grande".into());
    }
    let mut out = Vec::new();
    while let Some(b) = res.chunk().await.map_err(|_| NETWORK)? {
        if b.len() > max - out.len() {
            return Err("Respuesta demasiado grande".into());
        }
        out.extend_from_slice(&b);
        progress.received.store(out.len() as u64, Relaxed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_interrupts_an_unresponsive_server() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let tx = Transfer::default();
            let cancel = async {
                tokio::task::yield_now().await;
                tx.cancel();
            };
            let pending = tx.run::<()>(std::future::pending());
            let (r, _) = tokio::time::timeout(Duration::from_secs(2), async {
                tokio::join!(pending, cancel)
            })
            .await
            .unwrap();
            assert_eq!(r.unwrap_err(), CANCELLED);
            assert!(tx.run(async { Ok(()) }).await.is_err());
        });
    }
}
