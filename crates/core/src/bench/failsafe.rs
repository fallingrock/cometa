//! Asistente guiado de verificación de failsafe en banco USB (100 % SOLO LECTURA).
//! Nunca envía comandos de escritura a la FC: solo observa `Reading` (canales RC y
//! flags de armado / RXLOSS) mientras el piloto apaga y vuelve a encender su emisora.

use super::checks::Reading;
use std::time::{Duration, Instant};

/// Bit `RXLOSS` en `armingDisableFlags` de Betaflight (bit 2, valor 0x04).
const ARMING_FLAG_RXLOSS: u32 = 1 << 2;
/// Bit `FAILSAFE` en `armingDisableFlags` de Betaflight (bit 1, valor 0x02).
const ARMING_FLAG_FAILSAFE: u32 = 1 << 1;

/// Maximum wait for the receiver to report the loss after the TX is switched off.
const TX_OFF_TIMEOUT: Duration = Duration::from_secs(15);
/// Betaflight flags RXLOSS at once but holds the last channel value about 300 ms.
const FALLBACK_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FailsafeStep {
    #[default]
    Idle,
    /// Paso 1: comprobar enlace RC vivo con emisora encendida.
    CheckRcLink,
    /// Paso 2: pedir al piloto que apague la emisora y observar RXLOSS/failsafe.
    TurnOffTx,
    /// Paso 3: confirmar que el gas cae a valor de seguridad (≤ 1050 µs).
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
    /// When `TurnOffTx` / `ConfirmFailsafe` was entered (for the timeouts).
    turn_off_since: Option<Instant>,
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
        self.observe_at(r, Instant::now());
    }

    fn observe_at(&mut self, r: &Reading, now: Instant) {
        let rc_live = rc_has_signal(r);
        let rxloss = has_rxloss_or_failsafe(r);
        let throttle = r.rc.as_ref().and_then(|c| c.get(3).copied());

        match self.step {
            FailsafeStep::Idle | FailsafeStep::Passed | FailsafeStep::Failed => {}
            FailsafeStep::CheckRcLink => {
                if rc_live && !rxloss {
                    self.initial_throttle = throttle;
                    self.turn_off_since = Some(now);
                    self.step = FailsafeStep::TurnOffTx;
                    self.detail =
                        "Enlace RC detectado. Ahora APAGA la emisora (sin hélices) y espera."
                            .into();
                }
            }
            FailsafeStep::TurnOffTx => {
                if rxloss || !rc_live {
                    self.saw_rxloss = true;
                    self.turn_off_since = Some(now);
                    self.failsafe_throttle = throttle;
                    self.step = FailsafeStep::ConfirmFailsafe;
                    self.detail =
                        "Pérdida de emisora detectada: comprobando gas en valor de seguridad…"
                            .into();
                } else if self
                    .turn_off_since
                    .is_some_and(|t| now.saturating_duration_since(t) >= TX_OFF_TIMEOUT)
                {
                    self.step = FailsafeStep::Failed;
                    self.detail = "FALLO: 15 s con la emisora apagada y el receptor sigue sin declarar pérdida de señal (¿repite el último valor?). Revisa el failsafe del receptor.".into();
                }
            }
            FailsafeStep::ConfirmFailsafe => {
                // RXLOSS alone is not enough: the throttle must really drop.
                let Some(th) = throttle else {
                    if self
                        .turn_off_since
                        .is_some_and(|t| now.saturating_duration_since(t) >= TX_OFF_TIMEOUT)
                    {
                        self.step = FailsafeStep::Failed;
                        self.detail =
                            "FALLO: sin lectura del gas para confirmar el failsafe.".into();
                    }
                    return;
                };
                if th > 1050 {
                    if self
                        .turn_off_since
                        .is_some_and(|t| now.saturating_duration_since(t) < FALLBACK_TIMEOUT)
                    {
                        return;
                    }
                    self.step = FailsafeStep::Failed;
                    self.detail = format!(
                        "FALLO: el gas permaneció alto ({th} µs) en failsafe; debe bajar a 1050 µs o menos."
                    );
                    return;
                }
                self.failsafe_throttle = Some(th);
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
        wiz.observe(&reading(Some(vec![1500, 1500, 1500, 1000]), 0));
        assert_eq!(wiz.step, FailsafeStep::TurnOffTx);

        // 2. Emisora apagada → RXLOSS → ConfirmFailsafe
        wiz.observe(&reading(
            Some(vec![1500, 1500, 1500, 985]),
            ARMING_FLAG_RXLOSS,
        ));
        assert_eq!(wiz.step, FailsafeStep::ConfirmFailsafe);

        // 3. Confirma gas bajo → TurnOnTx
        wiz.observe(&reading(
            Some(vec![1500, 1500, 1500, 985]),
            ARMING_FLAG_RXLOSS,
        ));
        assert_eq!(wiz.step, FailsafeStep::TurnOnTx);

        // 4. Emisora encendida de nuevo → Passed
        wiz.observe(&reading(Some(vec![1500, 1500, 1500, 1000]), 0));
        assert_eq!(wiz.step, FailsafeStep::Passed);
        assert!(wiz.report_line().contains("PASS"));
    }

    fn at_confirm() -> FailsafeWizard {
        let mut wiz = FailsafeWizard::default();
        wiz.start();
        wiz.observe(&reading(Some(vec![1500, 1500, 1500, 1000]), 0));
        wiz.observe(&reading(
            Some(vec![1500, 1500, 1500, 1800]),
            ARMING_FLAG_RXLOSS,
        ));
        assert_eq!(wiz.step, FailsafeStep::ConfirmFailsafe);
        wiz
    }

    #[test]
    fn high_throttle_fails_even_with_rxloss_flag() {
        let mut wiz = at_confirm();
        wiz.observe_at(
            &reading(Some(vec![1500, 1500, 1500, 1800]), ARMING_FLAG_RXLOSS),
            Instant::now() + Duration::from_secs(3),
        );
        assert_eq!(wiz.step, FailsafeStep::Failed, "{}", wiz.detail);
    }

    #[test]
    fn the_receiver_gets_time_to_apply_its_fallback() {
        // The UI observes the same reading on every frame, and Betaflight flags
        // RXLOSS before the channel falls back.
        let mut wiz = at_confirm();
        let t0 = Instant::now();
        let held = reading(Some(vec![1500, 1500, 1500, 1500]), ARMING_FLAG_RXLOSS);
        wiz.observe_at(&held, t0);
        wiz.observe_at(&held, t0 + Duration::from_millis(500));
        assert_eq!(wiz.step, FailsafeStep::ConfirmFailsafe, "{}", wiz.detail);
        wiz.observe_at(
            &reading(Some(vec![1500, 1500, 1500, 985]), ARMING_FLAG_RXLOSS),
            t0 + Duration::from_millis(600),
        );
        assert_eq!(wiz.step, FailsafeStep::TurnOnTx);
    }

    #[test]
    fn low_throttle_passes_the_confirm_step() {
        let mut wiz = at_confirm();
        wiz.observe(&reading(
            Some(vec![1500, 1500, 1500, 1000]),
            ARMING_FLAG_RXLOSS,
        ));
        assert_eq!(wiz.step, FailsafeStep::TurnOnTx);
    }

    #[test]
    fn receiver_that_never_drops_fails_after_15_s() {
        let mut wiz = FailsafeWizard::default();
        wiz.start();
        let t0 = Instant::now();
        let live = reading(Some(vec![1500, 1500, 1500, 1000]), 0);
        wiz.observe_at(&live, t0);
        assert_eq!(wiz.step, FailsafeStep::TurnOffTx);
        wiz.observe_at(&live, t0 + Duration::from_secs(14));
        assert_eq!(wiz.step, FailsafeStep::TurnOffTx);
        wiz.observe_at(&live, t0 + Duration::from_secs(16));
        assert_eq!(wiz.step, FailsafeStep::Failed);
        assert!(wiz.detail.starts_with("FALLO"), "{}", wiz.detail);
    }
}
