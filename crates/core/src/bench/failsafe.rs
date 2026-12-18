//! Asistente guiado de verificación de failsafe en banco USB (100 % SOLO LECTURA).
//! Nunca envía comandos de escritura a la FC: solo observa `Reading` (canales RC y
//! flags de armado / RXLOSS) mientras el piloto apaga y vuelve a encender su emisora.

use super::checks::Reading;

/// Bit `RXLOSS` en `armingDisableFlags` de Betaflight (bit 2, valor 0x04).
const ARMING_FLAG_RXLOSS: u32 = 1 << 2;
/// Bit `FAILSAFE` en `armingDisableFlags` de Betaflight (bit 1, valor 0x02).
const ARMING_FLAG_FAILSAFE: u32 = 1 << 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FailsafeStep {
    #[default]
    Idle,
    /// Paso 1: comprobar enlace RC vivo con emisora encendida.
    CheckRcLink,
    /// Paso 2: pedir al piloto que apague la emisora y observar RXLOSS/failsafe.
    TurnOffTx,
    /// Paso 3: confirmar que el gas cae a valor de seguridad (≤ 1050 µs) o RXLOSS activo.
    ConfirmFailsafe,
    /// Paso 4: pedir al piloto que vuelva a encender la emisora y confirmar recuperación.
    TurnOnTx,
    /// Prueba superada.
    Passed,
    /// Prueba fallida con motivo.
    Failed,
}

#[derive(Debug, Clone, Default)]
pub struct FailsafeWizard {
    pub step: FailsafeStep,
    pub initial_throttle: Option<u16>,
    pub failsafe_throttle: Option<u16>,
    pub saw_rxloss: bool,
    pub detail: String,
}

impl FailsafeWizard {
    pub fn start(&mut self) {
        *self = Self {
            step: FailsafeStep::CheckRcLink,
            detail: "Enciende la emisora con hélices desmontadas para comprobar el enlace RC."
                .into(),
            ..Default::default()
        };
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Avanza el asistente observando exclusivamente la lectura de solo lectura.
    pub fn observe(&mut self, r: &Reading) {
        let rc_live = rc_has_signal(r);
        let rxloss = has_rxloss_or_failsafe(r);
        let throttle = r.rc.as_ref().and_then(|c| c.get(2).copied());

        match self.step {
            FailsafeStep::Idle | FailsafeStep::Passed | FailsafeStep::Failed => {}
            FailsafeStep::CheckRcLink => {
                if rc_live && !rxloss {
                    self.initial_throttle = throttle;
                    self.step = FailsafeStep::TurnOffTx;
                    self.detail =
                        "Enlace RC detectado. Ahora APAGA la emisora (sin hélices) y espera."
                            .into();
                }
            }
            FailsafeStep::TurnOffTx => {
                if rxloss || !rc_live {
                    self.saw_rxloss = true;
                    self.failsafe_throttle = throttle;
                    self.step = FailsafeStep::ConfirmFailsafe;
                    self.detail =
                        "Pérdida de emisora detectada: comprobando gas en valor de seguridad…"
                            .into();
                }
            }
            FailsafeStep::ConfirmFailsafe => {
                if !(rxloss || throttle.is_some_and(|th| th <= 1050)) {
                    self.step = FailsafeStep::Failed;
                    self.detail = match throttle {
                        Some(th) if th > 1100 && !rxloss => format!(
                            "FALLO: el gas permaneció alto ({th} µs) sin entrar en failsafe."
                        ),
                        _ => "FALLO: sin pérdida de emisora ni gas en valor de seguridad.".into(),
                    };
                    return;
                }
                if let Some(th) = throttle.filter(|&th| th <= 1050) {
                    self.failsafe_throttle = Some(th);
                }
                self.step = FailsafeStep::TurnOnTx;
                self.detail =
                    "Failsafe confirmado en tierra. Ahora ENCIENDE la emisora para comprobar la recuperación."
                        .into();
            }
            FailsafeStep::TurnOnTx => {
                if rc_live && !rxloss {
                    self.step = FailsafeStep::Passed;
                    self.detail =
                        "Prueba de failsafe superada: corte limpio y recuperación RC correcta."
                            .into();
                }
            }
        }
    }

    /// Líneas de resumen para añadir al informe del banco USB.
    pub fn report_line(&self) -> String {
        match self.step {
            FailsafeStep::Passed => format!(
                "Failsafe guiado: PASS (RXLOSS={}, gas failsafe={})",
                if self.saw_rxloss { "sí" } else { "no" },
                self.failsafe_throttle
                    .map(|v| format!("{v} µs"))
                    .unwrap_or_else(|| "—".into())
            ),
            FailsafeStep::Failed => format!("Failsafe guiado: FAIL ({})", self.detail),
            _ => "Failsafe guiado: no ejecutado".into(),
        }
    }
}

fn rc_has_signal(r: &Reading) -> bool {
    r.rc.as_ref()
        .is_some_and(|ch| ch.len() >= 4 && ch[..4].iter().all(|&v| (850..=2150).contains(&v)))
}

fn has_rxloss_or_failsafe(r: &Reading) -> bool {
    r.status
        .as_ref()
        .is_some_and(|s| (s.arming_flags & (ARMING_FLAG_RXLOSS | ARMING_FLAG_FAILSAFE)) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::proto::Status;

    fn reading(rc: Option<Vec<u16>>, arming_flags: u32) -> Reading {
        Reading {
            rc,
            status: Some(Status {
                cycle_us: 125,
                load_pct: 12,
                arming_flags,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn full_readonly_failsafe_sequence_passes() {
        let mut wiz = FailsafeWizard::default();
        wiz.start();
        assert_eq!(wiz.step, FailsafeStep::CheckRcLink);

        // 1. Emisora encendida → pasa a TurnOffTx
        wiz.observe(&reading(Some(vec![1500, 1500, 1000, 1500]), 0));
        assert_eq!(wiz.step, FailsafeStep::TurnOffTx);

        // 2. Emisora apagada → RXLOSS → ConfirmFailsafe
        wiz.observe(&reading(
            Some(vec![1500, 1500, 985, 1500]),
            ARMING_FLAG_RXLOSS,
        ));
        assert_eq!(wiz.step, FailsafeStep::ConfirmFailsafe);

        // 3. Confirma gas bajo → TurnOnTx
        wiz.observe(&reading(
            Some(vec![1500, 1500, 985, 1500]),
            ARMING_FLAG_RXLOSS,
        ));
        assert_eq!(wiz.step, FailsafeStep::TurnOnTx);

        // 4. Emisora encendida de nuevo → Passed
        wiz.observe(&reading(Some(vec![1500, 1500, 1000, 1500]), 0));
        assert_eq!(wiz.step, FailsafeStep::Passed);
        assert!(wiz.report_line().contains("PASS"));
    }
}
