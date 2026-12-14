//! Candados y buses de revisión compartidos por la UI.
//!
//! Un pánico dentro de un hilo que sujeta un `Mutex` envenena el candado y
//! `.unwrap()` convertiría un fallo recuperable en un aborto de la app entera.
//! [`lock`] recupera el dato envenenado y sigue.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Sujeta el candado aunque el mutex esté envenenado por un pánico anterior.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Default)]
struct RevisionInner {
    maps: AtomicU64,
    models: AtomicU64,
    missions: AtomicU64,
    plans: AtomicU64,
    batteries: AtomicU64,
}

/// Contadores monótonos por colección: la UI repinta solo lo que cambió.
#[derive(Debug, Clone, Default)]
pub struct RevisionBus {
    inner: Arc<RevisionInner>,
}

macro_rules! revision_counter {
    ($get:ident, $bump:ident, $field:ident) => {
        pub fn $get(&self) -> u64 {
            self.inner.$field.load(Ordering::Acquire)
        }

        /// Sube el contador y devuelve la revisión nueva.
        pub fn $bump(&self) -> u64 {
            self.inner.$field.fetch_add(1, Ordering::Release) + 1
        }
    };
}

impl RevisionBus {
    pub fn new() -> Self {
        Self::default()
    }

    revision_counter!(maps, bump_maps, maps);
    revision_counter!(models, bump_models, models);
    revision_counter!(missions, bump_missions, missions);
    revision_counter!(plans, bump_plans, plans);
    revision_counter!(batteries, bump_batteries, batteries);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_recovers_from_a_poisoned_mutex() {
        let m = Arc::new(Mutex::new(7));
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

    #[test]
    fn clones_share_monotonic_bumps() {
        let bus = RevisionBus::new();
        let clone = bus.clone();
        assert_eq!(bus.maps(), 0);
        assert_eq!(clone.bump_maps(), 1);
        assert_eq!(bus.maps(), 1);
        assert_eq!(bus.bump_maps(), 2);
        assert_eq!(clone.bump_models(), 1);
        assert_eq!(bus.models(), 1);
        assert_eq!(clone.bump_missions(), 1);
        assert_eq!(bus.bump_plans(), 1);
        assert_eq!(bus.bump_batteries(), 1);
        assert_eq!(bus.missions(), 1);
        assert_eq!(bus.plans(), 1);
        assert_eq!(bus.batteries(), 1);
        // Cada contador es independiente.
        assert_eq!(bus.maps(), 2);
    }
}
