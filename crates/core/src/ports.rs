//! Puerta única para abrir puertos serie.
//!
//! **Por qué.** El VCP USB de una controladora Betaflight es su puerto MSP. Un byte
//! `R` (0x52) seguido de 100 ms de silencio la reinicia al bootloader (DFU; otro
//! byte lo cancela), y un `#` (0x23) seguido de 100 ms de silencio la mete en el
//! CLI (`msp_serial.c`, `io/serial.c`, Betaflight 4.5). Una trama CRSF de canales
//! lleva esos bytes, y basta con que la sesión se cierre justo después. Por eso ningún camino de Cometa abre un puerto serie
//! sin pasar por aquí; `tests/serial_gate.rs` falla si aparece otro `open`.
//!
//! Reglas, por VID:PID USB resuelto con `serialport::available_ports`:
//! - VCP de controladora: nunca.
//! - Puentes USB-serie (CP210x, CH34x, FTDI, PL2303, USB del ESP32): solo si el
//!   usuario ha elegido ese puerto, nunca en un sondeo. Los usan módulos ELRS y GPS,
//!   pero también controladoras antiguas.
//! - Puertos sin identificar: igual que los puentes.
//! - El resto (receptores GNSS con USB propio, PCI, Bluetooth): libres.
//!
//! Al abrir, DTR y RTS quedan a falso: los módulos ELRS con ESP32 se reinician (o
//! entran en su bootloader) con esas líneas.

use std::time::Duration;

use serialport::{SerialPort, SerialPortInfo, SerialPortType};

pub const CONTROLADORA: &str = "Es una controladora de vuelo: Cometa no abre este puerto";
pub const SOLO_ELEGIDO: &str = "Puerto USB-serie genérico: no se abre automáticamente";
pub const NO_CONECTADO: &str = "Puerto no conectado";

/// VID:PID con los que enumera el firmware de una controladora (VCP). Fuentes:
/// Betaflight `src/platform/STM32/usbd_desc.c` (0483:5740, compuesto HID 3256),
/// `src/platform/GD32/usb_f4/usbd_desc.c` (28E9:018A) y la lista `serialDevices`
/// de betaflight-configurator `src/js/protocols/devices.ts` (AT32 2E3C:5740,
/// APM32, X32, UM32, WCH, RP2350, ST-Link). INAV usa también 0483:5740.
pub const FC_VCP: [(u16, u16); 10] = [
    (0x0483, 0x5740), // STM32
    (0x0483, 0x3256), // STM32 VCP + HID
    (0x0483, 0x374e), // ST-Link VCP (placas Nucleo)
    (0x28e9, 0x018a), // GD32
    (0x2e3c, 0x5740), // AT32
    (0x314b, 0x5740), // APM32
    (0x3997, 0x5740), // X32
    (0x396a, 0x1000), // UM32
    (0x1a86, 0xe205), // WCH CH32
    (0x2e8a, 0x0009), // RP2350
];

/// Fabricantes de puentes USB-serie genéricos: FTDI, Prolific, Silicon Labs
/// (CP210x), WCH (CH34x, CH9102) y Espressif (USB-serie/JTAG del ESP32-S3/C3).
const BRIDGE_VIDS: [u16; 5] = [0x0403, 0x067b, 0x10c4, 0x1a86, 0x303a];

/// Decisión pura sobre una lista de puertos ya enumerada (testeable sin hardware).
pub fn decidir(ports: &[SerialPortInfo], name: &str, explicit: bool) -> Result<(), &'static str> {
    let port = ports
        .iter()
        .find(|p| p.port_name == name)
        .ok_or(NO_CONECTADO)?;
    match &port.port_type {
        SerialPortType::UsbPort(u) => {
            let firmware = [&u.manufacturer, &u.product]
                .into_iter()
                .flatten()
                .any(|s| {
                    let s = s.to_ascii_lowercase();
                    s.contains("betaflight") || s.contains("inav")
                });
            if firmware || FC_VCP.contains(&(u.vid, u.pid)) {
                Err(CONTROLADORA)
            } else if BRIDGE_VIDS.contains(&u.vid) && !explicit {
                Err(SOLO_ELEGIDO)
            } else {
                Ok(())
            }
        }
        SerialPortType::PciPort | SerialPortType::BluetoothPort => Ok(()),
        SerialPortType::Unknown if explicit => Ok(()),
        SerialPortType::Unknown => Err(SOLO_ELEGIDO),
    }
}

/// `explicit_user_choice`: el usuario ha elegido este puerto concreto (selector
/// CRSF). Un nombre guardado o un sondeo no cuentan: Windows renumera los COM.
pub fn puerto_permitido(name: &str, explicit_user_choice: bool) -> Result<(), &'static str> {
    let ports = serialport::available_ports().map_err(|_| NO_CONECTADO)?;
    decidir(&ports, name, explicit_user_choice)
}

/// El único `serialport::new` de la app: puerta, apertura y DTR/RTS a falso.
pub fn abrir(
    name: &str,
    baud: u32,
    timeout: Duration,
    explicit_user_choice: bool,
) -> Result<Box<dyn SerialPort>, String> {
    puerto_permitido(name, explicit_user_choice)?;
    let mut port = serialport::new(name, baud)
        .timeout(timeout)
        .dtr_on_open(false)
        .open()
        .map_err(|e| e.to_string())?;
    // Algunos puertos (Bluetooth, PCI sin líneas de control) no admiten RTS.
    let _ = port.write_request_to_send(false);
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serialport::UsbPortInfo;

    fn usb(name: &str, vid: u16, pid: u16, manufacturer: Option<&str>) -> SerialPortInfo {
        SerialPortInfo {
            port_name: name.into(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid,
                pid,
                serial_number: None,
                manufacturer: manufacturer.map(Into::into),
                product: None,
            }),
        }
    }

    fn other(name: &str, port_type: SerialPortType) -> SerialPortInfo {
        SerialPortInfo {
            port_name: name.into(),
            port_type,
        }
    }

    fn bench() -> Vec<SerialPortInfo> {
        vec![
            usb("COM3", 0x0483, 0x5740, Some("Betaflight")),
            usb("COM4", 0x2e3c, 0x5740, None),
            usb("COM5", 0x28e9, 0x018a, None),
            usb("COM6", 0x10c4, 0xea60, Some("Silicon Labs")),
            usb("COM7", 0x1a86, 0x7523, None),
            usb("COM8", 0x0403, 0x6001, Some("FTDI")),
            usb("COM9", 0x1546, 0x01a8, Some("u-blox AG")),
            usb("COM10", 0x1209, 0x0001, Some("Betaflight")),
            usb("COM12", 0x0483, 0x374e, None),
            other("COM1", SerialPortType::PciPort),
            other("COM11", SerialPortType::Unknown),
        ]
    }

    #[test]
    fn a_flight_controller_is_never_opened() {
        let ports = bench();
        // STM32, AT32, GD32, un VID desconocido que se anuncia como Betaflight y ST-Link.
        for name in ["COM3", "COM4", "COM5", "COM10", "COM12"] {
            for explicit in [false, true] {
                assert_eq!(decidir(&ports, name, explicit), Err(CONTROLADORA), "{name}");
            }
        }
    }

    #[test]
    fn bridges_open_only_when_the_user_chose_them() {
        let ports = bench();
        for name in ["COM6", "COM7", "COM8", "COM11"] {
            assert_eq!(decidir(&ports, name, false), Err(SOLO_ELEGIDO), "{name}");
            assert_eq!(decidir(&ports, name, true), Ok(()), "{name}");
        }
    }

    #[test]
    fn receivers_and_plain_ports_open_in_a_probe() {
        let ports = bench();
        for name in ["COM9", "COM1"] {
            assert_eq!(decidir(&ports, name, false), Ok(()), "{name}");
        }
    }

    #[test]
    fn a_saved_name_that_now_belongs_to_the_controller_is_refused() {
        // Windows renumeró: el COM5 guardado del receptor es ahora la controladora.
        let before = [usb("COM5", 0x1546, 0x01a8, None)];
        let after = [usb("COM5", 0x0483, 0x5740, None)];
        assert_eq!(decidir(&before, "COM5", false), Ok(()));
        assert_eq!(decidir(&after, "COM5", false), Err(CONTROLADORA));
        assert_eq!(decidir(&after, "COM6", true), Err(NO_CONECTADO));
        assert_eq!(decidir(&[], "COM5", true), Err(NO_CONECTADO));
    }
}
