//! Candados compartidos por la UI.
//!
//! Un pánico dentro de un hilo que sujeta un `Mutex` envenena el candado y
//! `.unwrap()` convertiría un fallo recuperable en un aborto de la app entera.
//! [`lock`] recupera el dato envenenado y sigue.

use std::sync::{Mutex, MutexGuard};

/// Sujeta el candado aunque el mutex esté envenenado por un pánico anterior.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_recovers_from_a_poisoned_mutex() {
        let m = Mutex::new(7);
        // Envenenar desde el propio hilo del test: el panic ocurre sujetando
        // el guard y el candado queda envenenado al desenrollar (sin join que
        // pueda quedarse bloqueado esperando al otro hilo).
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = m.lock().unwrap();
            panic!("envenena el candado a propósito");
        }));
        assert!(panicked.is_err(), "el panic debe propagarse");
        assert!(m.lock().is_err(), "el candado debe quedar envenenado");
        let mut guard = lock(&m);
        assert_eq!(*guard, 7);
        *guard = 9;
        drop(guard);
        assert_eq!(*lock(&m), 9);
    }
}
