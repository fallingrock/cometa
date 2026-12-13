//! Máquina de estados pura para **B13 (Test guiado de ejes)** sobre `MSP_ATTITUDE`.
//!
//! Comprueba paso a paso que inclinar el dron en roll, pitch y yaw mueve el eje
//! esperado con el signo correcto, detectando ejes invertidos, cruzados o sin
//! respuesta. Sin I/O ni hilos: testeable directamente con actitudes sintéticas.

use super::proto::Attitude;
use serde::Serialize;

/// Umbral de inclinación para roll y pitch (grados).
pub const TILT_THRESHOLD_DEG: f32 = 18.0;
/// Umbral de giro para yaw (grados).
pub const YAW_THRESHOLD_DEG: f32 = 20.0;
/// Margen de reposo para considerar que el eje volvió cerca del centro.
const NEUTRAL_BAND_DEG: f32 = 10.0;
/// Umbral máximo del eje esperado cuando se detecta un eje cruzado.
const CROSSED_EXPECTED_MAX_DEG: f32 = 8.0;
/// Tiempo máximo sin respuesta antes de marcar el paso como `NoResponse`.
pub const STEP_TIMEOUT_S: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AxisStep {
    RollRight,
    RollLeft,
    PitchUp,
    PitchDown,
    YawRight,
    YawLeft,
}

impl AxisStep {
    pub const ALL: [Self; 6] = [
        Self::RollRight,
        Self::RollLeft,
        Self::PitchUp,
        Self::PitchDown,
        Self::YawRight,
        Self::YawLeft,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::RollRight => 0,
            Self::RollLeft => 1,
            Self::PitchUp => 2,
            Self::PitchDown => 3,
            Self::YawRight => 4,
            Self::YawLeft => 5,
        }
    }

    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    /// Etiqueta corta del paso (se traduce con `ui.tsv`).
    pub fn label(self) -> &'static str {
        match self {
            Self::RollRight => "Roll derecha",
            Self::RollLeft => "Roll izquierda",
            Self::PitchUp => "Pitch morro arriba",
            Self::PitchDown => "Pitch morro abajo",
            Self::YawRight => "Yaw horario",
            Self::YawLeft => "Yaw antihorario",
        }
    }

    /// Instrucción guiada para el usuario (se traduce con `ui.tsv`).
    pub fn prompt(self) -> &'static str {
        match self {
            Self::RollRight => "Inclina el dron a la derecha (unos 25°).",
            Self::RollLeft => "Inclina el dron a la izquierda (unos 25°).",
            Self::PitchUp => "Levanta el morro (unos 25°).",
            Self::PitchDown => "Baja el morro (unos 25°).",
            Self::YawRight => "Gira el dron en sentido horario (unos 30°).",
            Self::YawLeft => "Gira el dron en sentido antihorario (unos 30°).",
        }
    }

    pub fn threshold_deg(self) -> f32 {
        match self {
            Self::YawRight | Self::YawLeft => YAW_THRESHOLD_DEG,
            _ => TILT_THRESHOLD_DEG,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AxisStepOutcome {
    Pending,
    Pass,
    Inverted,
    Crossed,
    NoResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum AxisTestPhase {
    #[default]
    Idle,
    Running(AxisStep),
    Finished,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AxisTest {
    pub phase: AxisTestPhase,
    pub outcomes: [AxisStepOutcome; 6],
    /// Actitud de reposo tomada al iniciar el test (referencia para roll y pitch).
    pub base_attitude: Attitude,
    /// Rumbo capturado al iniciar cada paso de yaw.
    pub yaw_base_deg: f32,
    /// Tiempo transcurrido en el paso actual.
    pub step_elapsed_s: f32,
    /// Último progreso relativo del eje esperado (0.0..=1.0).
    pub step_progress: f32,
    /// Evita marcar invertido al entrar en el paso opuesto antes de volver al centro.
    #[serde(skip)]
    saw_neutral: bool,
}

impl Default for AxisTest {
    fn default() -> Self {
        Self {
            phase: AxisTestPhase::Idle,
            outcomes: [AxisStepOutcome::Pending; 6],
            base_attitude: Attitude::default(),
            yaw_base_deg: 0.0,
            step_elapsed_s: 0.0,
            step_progress: 0.0,
            saw_neutral: true,
        }
    }
}

/// Diferencia angular envuelta en `(-180, 180]`.
pub fn wrap_deg(mut delta: f32) -> f32 {
    while delta > 180.0 {
        delta -= 360.0;
    }
    while delta <= -180.0 {
        delta += 360.0;
    }
    delta
}

impl AxisTest {
    /// Arranca el test guiado tomando `baseline` como postura de referencia.
    pub fn start(&mut self, baseline: Attitude) {
        *self = Self {
            phase: AxisTestPhase::Running(AxisStep::RollRight),
            outcomes: [AxisStepOutcome::Pending; 6],
            base_attitude: baseline,
            yaw_base_deg: baseline.yaw_deg,
            step_elapsed_s: 0.0,
            step_progress: 0.0,
            saw_neutral: true,
        };
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_running(&self) -> bool {
        matches!(self.phase, AxisTestPhase::Running(_))
    }

    pub fn passed_count(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|&&o| o == AxisStepOutcome::Pass)
            .count()
    }

    pub fn completed_count(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|&&o| o != AxisStepOutcome::Pending)
            .count()
    }

    pub fn has_no_response(&self) -> bool {
        self.outcomes.contains(&AxisStepOutcome::NoResponse)
    }

    pub fn has_misaligned(&self) -> bool {
        self.outcomes
            .iter()
            .any(|o| matches!(o, AxisStepOutcome::Inverted | AxisStepOutcome::Crossed))
    }

    /// Marca el paso actual como sin respuesta y avanza al siguiente.
    pub fn mark_no_response(&mut self, current_attitude: Attitude) {
        if let AxisTestPhase::Running(step) = self.phase {
            self.finish_step(step, AxisStepOutcome::NoResponse, current_attitude);
        }
    }

    /// Alimenta una muestra de `MSP_ATTITUDE` y el tiempo `dt_s` desde la anterior.
    pub fn update(&mut self, att: Attitude, dt_s: f32) {
        let AxisTestPhase::Running(step) = self.phase else {
            return;
        };
        let d_roll = att.roll_deg - self.base_attitude.roll_deg;
        let d_pitch = att.pitch_deg - self.base_attitude.pitch_deg;
        let d_yaw = wrap_deg(att.yaw_deg - self.yaw_base_deg);

        let (signed_expected, other_abs, other_thresh) = match step {
            AxisStep::RollRight => (d_roll, d_pitch.abs(), TILT_THRESHOLD_DEG),
            AxisStep::RollLeft => (-d_roll, d_pitch.abs(), TILT_THRESHOLD_DEG),
            AxisStep::PitchUp => (d_pitch, d_roll.abs(), TILT_THRESHOLD_DEG),
            AxisStep::PitchDown => (-d_pitch, d_roll.abs(), TILT_THRESHOLD_DEG),
            AxisStep::YawRight => (d_yaw, d_roll.abs().max(d_pitch.abs()), 25.0),
            AxisStep::YawLeft => (-d_yaw, d_roll.abs().max(d_pitch.abs()), 25.0),
        };

        let thresh = step.threshold_deg();
        if signed_expected.abs() < NEUTRAL_BAND_DEG {
            self.saw_neutral = true;
        }
        self.step_progress = (signed_expected.max(0.0) / thresh).clamp(0.0, 1.0);

        if signed_expected >= thresh && signed_expected >= other_abs * 1.2 {
            self.finish_step(step, AxisStepOutcome::Pass, att);
            return;
        }
        if self.saw_neutral && -signed_expected >= thresh && (-signed_expected) >= other_abs * 1.2 {
            self.finish_step(step, AxisStepOutcome::Inverted, att);
            return;
        }
        if other_abs >= other_thresh && signed_expected.abs() < CROSSED_EXPECTED_MAX_DEG {
            self.finish_step(step, AxisStepOutcome::Crossed, att);
            return;
        }

        self.step_elapsed_s += dt_s.max(0.0);
        if self.step_elapsed_s >= STEP_TIMEOUT_S {
            self.finish_step(step, AxisStepOutcome::NoResponse, att);
        }
    }

    fn finish_step(&mut self, step: AxisStep, outcome: AxisStepOutcome, att: Attitude) {
        self.outcomes[step.index()] = outcome;
        self.step_elapsed_s = 0.0;
        self.step_progress = 0.0;
        match step.next() {
            Some(next) => {
                self.phase = AxisTestPhase::Running(next);
                if matches!(next, AxisStep::YawRight | AxisStep::YawLeft) {
                    self.yaw_base_deg = att.yaw_deg;
                    self.saw_neutral = true;
                } else {
                    let axis_abs = match next {
                        AxisStep::RollRight | AxisStep::RollLeft => {
                            (att.roll_deg - self.base_attitude.roll_deg).abs()
                        }
                        _ => (att.pitch_deg - self.base_attitude.pitch_deg).abs(),
                    };
                    self.saw_neutral = axis_abs < NEUTRAL_BAND_DEG;
                }
            }
            None => {
                self.phase = AxisTestPhase::Finished;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(roll: f32, pitch: f32, yaw: f32) -> Attitude {
        Attitude {
            roll_deg: roll,
            pitch_deg: pitch,
            yaw_deg: yaw,
        }
    }

    #[test]
    fn guided_six_step_happy_path_passes_including_yaw_wrap() {
        let mut t = AxisTest::default();
        t.start(att(0.5, -0.5, 350.0));
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::RollRight));

        // Paso 1: roll derecha (+22°)
        t.update(att(22.5, -0.5, 350.0), 0.1);
        assert_eq!(t.outcomes[0], AxisStepOutcome::Pass);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::RollLeft));

        // Todavía inclinado a +22° al entrar en RollLeft: NO debe marcar invertido.
        t.update(att(22.0, -0.5, 350.0), 0.1);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::RollLeft));

        // Paso 2: vuelve y se inclina a la izquierda (-22°)
        t.update(att(0.0, 0.0, 350.0), 0.1);
        t.update(att(-20.0, 0.0, 350.0), 0.1);
        assert_eq!(t.outcomes[1], AxisStepOutcome::Pass);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::PitchUp));

        // Paso 3: pitch morro arriba (+21°)
        t.update(att(0.0, 21.0, 350.0), 0.1);
        assert_eq!(t.outcomes[2], AxisStepOutcome::Pass);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::PitchDown));

        // Paso 4: pitch morro abajo (-21°)
        t.update(att(0.0, -21.0, 350.0), 0.1);
        assert_eq!(t.outcomes[3], AxisStepOutcome::Pass);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::YawRight));

        // Paso 5: yaw horario cruzando 360° (350° -> 15° = +25°)
        t.update(att(0.0, 0.0, 15.0), 0.1);
        assert_eq!(t.outcomes[4], AxisStepOutcome::Pass);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::YawLeft));

        // Paso 6: yaw antihorario cruzando 0° (15° -> 350° = -25°)
        t.update(att(0.0, 0.0, 350.0), 0.1);
        assert_eq!(t.outcomes[5], AxisStepOutcome::Pass);
        assert_eq!(t.phase, AxisTestPhase::Finished);
        assert_eq!(t.passed_count(), 6);
        assert!(!t.has_misaligned());
        assert!(!t.has_no_response());
    }

    #[test]
    fn detects_inverted_crossed_and_no_response() {
        let mut t = AxisTest::default();
        t.start(att(0.0, 0.0, 90.0));
        // Paso 1 (RollRight): se mueve en sentido opuesto (-22°) -> Inverted.
        t.update(att(-22.0, 0.0, 90.0), 0.1);
        assert_eq!(t.outcomes[0], AxisStepOutcome::Inverted);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::RollLeft));

        // Paso 2 (RollLeft): vuelve a neutro, luego se mueve Pitch (+24°) -> Crossed.
        t.update(att(0.0, 0.0, 90.0), 0.1);
        t.update(att(1.0, 24.0, 90.0), 0.1);
        assert_eq!(t.outcomes[1], AxisStepOutcome::Crossed);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::PitchUp));

        // Paso 3 (PitchUp): sin respuesta durante 12 s -> NoResponse.
        t.update(att(0.0, 0.0, 90.0), 6.0);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::PitchUp));
        t.update(att(0.0, 1.0, 90.0), 6.5);
        assert_eq!(t.outcomes[2], AxisStepOutcome::NoResponse);
        assert_eq!(t.phase, AxisTestPhase::Running(AxisStep::PitchDown));
        assert!(t.has_misaligned());
        assert!(t.has_no_response());
    }
}
