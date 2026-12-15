//! Instancia única: mutex con nombre en Windows y flock de un fichero de bloqueo en
//! macOS/Linux. Una segunda instancia restauraría los perfiles Wi-Fi que la primera
//! acaba de pausar, así que se cierra sin tocar nada.

use std::{io, path::Path};

/// El cierre del fichero o del handle libera el bloqueo al salir de la aplicación.
pub struct InstanceGuard {
    #[cfg(not(windows))]
    _file: std::fs::File,
    #[cfg(windows)]
    _mutex: std::os::windows::io::OwnedHandle,
}

/// Solo `Ok(None)` confirma que hay otra instancia. Los errores de acceso al
/// perfil o al bloqueo deben detener el arranque sin esperar a que se libere.
pub fn acquire(dir: &Path) -> io::Result<Option<InstanceGuard>> {
    std::fs::create_dir_all(dir)?;
    #[cfg(windows)]
    {
        acquire_mutex("Local\\cometa-rs")
    }
    #[cfg(not(windows))]
    {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(dir.join("cometa-rs.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(InstanceGuard { _file: file })),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }
}

#[cfg(windows)]
fn acquire_mutex(name: &str) -> io::Result<Option<InstanceGuard>> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let raw = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    let status = unsafe { GetLastError() };
    if raw.is_null() {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    // CreateMutexW devuelve un handle propio incluso cuando el mutex ya existe.
    // OwnedHandle también lo cierra al salir por la rama de contención.
    let mutex = unsafe { OwnedHandle::from_raw_handle(raw) };
    if status == ERROR_ALREADY_EXISTS {
        return Ok(None);
    }
    Ok(Some(InstanceGuard { _mutex: mutex }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_file_is_not_a_second_instance() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join("profile");
        std::fs::write(&profile, b"sentinel").unwrap();
        assert!(acquire(&profile).is_err());
        assert_eq!(std::fs::read(profile).unwrap(), b"sentinel");
    }

    #[cfg(not(windows))]
    #[test]
    fn inaccessible_lock_is_not_a_second_instance() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("cometa-rs.lock")).unwrap();
        assert!(acquire(tmp.path()).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn invalid_mutex_name_does_not_allow_unprotected_startup() {
        // Las barras inversas solo son válidas en el prefijo del espacio de nombres.
        assert!(acquire_mutex(r"Local\cometa-test\invalid").is_err());
    }

    #[test]
    fn only_a_live_guard_blocks_another_instance() {
        #[cfg(not(windows))]
        let tmp = tempfile::tempdir().unwrap();
        #[cfg(not(windows))]
        let attempt = || acquire(&tmp.path().join("fresh-profile"));
        // Un mutex de prueba separado evita interferir con la aplicación real.
        #[cfg(windows)]
        let attempt = || acquire_mutex(&format!(r"Local\cometa-test-{}", std::process::id()));

        let first = attempt().unwrap().expect("first instance");
        assert!(attempt().unwrap().is_none());
        drop(first);
        assert!(attempt().unwrap().is_some());
    }
}
