//! Ningún puerto serie se abre fuera de la puerta `ports::abrir`: el VCP de una
//! controladora Betaflight se reinicia a DFU o entra en el CLI con un `R` o un `#`
//! sueltos, y una trama CRSF puede llevarlos (ver `src/ports.rs`).
//!
//! Se comprueba sobre el código fuente de todo `crates/`, como `ui_density.rs`.

use std::path::{Path, PathBuf};

/// Únicos ficheros que pueden llamar a `serialport::new`, con su motivo.
const ALLOWED: [&str; 3] = [
    // La propia puerta.
    "core/src/ports.rs",
    // Driver MSP de vuelo: no se instancia en la app (docs/DRIVERS.md).
    "core/src/drivers/betaflight.rs",
    // Futuro banco USB de solo lectura, que habla MSP con la controladora a propósito.
    "core/src/bench/link.rs",
];

/// Líneas `(número, texto)` que abren un puerto por su cuenta.
fn direct_opens(src: &str) -> Vec<(usize, String)> {
    src.lines()
        .enumerate()
        .filter(|(_, l)| {
            let code = l.split("//").next().unwrap_or_default();
            let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
            compact.contains("serialport::new")
                || compact.contains("SerialPortBuilder")
                || (compact.starts_with("useserialport::") && compact.contains("new"))
        })
        .map(|(i, l)| (i + 1, l.trim().to_owned()))
        .collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_serial_port_opens_through_the_gate() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_files(&crates, &mut files);
    assert!(
        files.len() > 50,
        "no se ha leído el código: {}",
        crates.display()
    );
    let mut offenders = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(&crates)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // Este fichero cita el patrón en sus propios ejemplos.
        if ALLOWED.contains(&rel.as_str()) || rel == "core/tests/serial_gate.rs" {
            continue;
        }
        let src = std::fs::read_to_string(&file).unwrap();
        for (line, text) in direct_opens(&src) {
            offenders.push(format!("crates/{rel}:{line}: {text}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "abre el puerto con cometa_core::ports::abrir (o añade el fichero, con su motivo, \
         a ALLOWED):\n{}",
        offenders.join("\n")
    );
}

#[test]
fn the_detector_sees_a_direct_open() {
    // El detector debe fallar de verdad, no pasar por vacío.
    let src = "let p = serialport::new(&name, 115_200)\n    .open();";
    assert_eq!(direct_opens(src).len(), 1);
    assert_eq!(direct_opens("use serialport::{new, SerialPort};").len(), 1);
    assert_eq!(direct_opens("serialport :: new(x, 9600)").len(), 1);
    assert!(direct_opens("// serialport::new(x) en un comentario").is_empty());
    assert!(direct_opens("let p = ports::abrir(&name, 9600, t, true)?;").is_empty());
}
