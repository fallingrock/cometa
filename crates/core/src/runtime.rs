//! Runtime Tokio compartido para el trabajo async de la app (HTTP, LLM, descargas).
//!
//! Un runtime por llamada creaba un parque de hilos por comprobación; uno solo,
//! creado la primera vez y reutilizado, basta. Los hilos COM/WinRT de
//! `ble`/`winrt_ble`/`position` siguen con el suyo: no pueden compartir runtime.

use std::sync::OnceLock;

static IO: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();

/// Runtime multi-hilo compartido (2 workers). Si el runtime no se pudo crear la
/// primera vez, el error se recuerda y se devuelve igual en las siguientes llamadas.
pub fn io() -> Result<&'static tokio::runtime::Runtime, String> {
    IO.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("cometa-io")
            .enable_all()
            .build()
            .map_err(|e| format!("no se pudo crear el runtime de E/S: {e}"))
    })
    .as_ref()
    .map_err(|e| e.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_runs_async_work_and_is_shared() {
        let rt = io().expect("runtime");
        assert_eq!(rt.block_on(async { 20 + 22 }), 42);
        let again = io().expect("runtime");
        assert!(
            std::ptr::eq(rt, again),
            "io() debe devolver el mismo runtime"
        );
    }
}
