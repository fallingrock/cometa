//! Names shared by the menu pages: which page a key opens, the settings
//! sections, the notes of each version and the searches that ignore accents.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Tab {
    #[default]
    Connection,
    Settings,
    Log,
    Replay,
    Pad,
    Fauna,
    Assistant,
    Autopilot,
}

impl Tab {
    #[cfg(test)]
    pub(crate) const ALL: [Tab; 7] = [
        Tab::Connection,
        Tab::Settings,
        Tab::Log,
        Tab::Replay,
        Tab::Pad,
        Tab::Fauna,
        Tab::Assistant,
    ];

    /// Fuente única del orden visual, la cruceta y los atajos F1…F7.
    pub(crate) const NAV: [Tab; 7] = [
        Tab::Connection,
        Tab::Fauna,
        Tab::Log,
        Tab::Replay,
        Tab::Pad,
        Tab::Assistant,
        Tab::Settings,
    ];

    /// Pestaña que abre la tecla Fn (1..7), en el orden de la nav.
    pub fn from_fkey(n: u8) -> Self {
        if n == 10 {
            return Self::Autopilot;
        }
        Self::NAV
            .get((n.clamp(1, 7) - 1) as usize)
            .copied()
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    #[default]
    Flight,
    Safety,
    Zones,
    Video,
    Practice,
    Links,
    System,
    Keys,
    Stream,
}

// ---------------------------------------------------------------------------
// CONEXIÓN
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// AJUSTES
// ---------------------------------------------------------------------------

/// Minúsculas sin tildes, para buscar «video» y encontrar «vídeo».
pub(crate) fn fold(s: &str) -> String {
    s.to_lowercase()
        .replace('ß', "ss")
        .replace('æ', "ae")
        .replace('œ', "oe")
        .chars()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' => 'c',
            'é' | 'è' | 'ê' | 'ë' | 'ę' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ı' => 'i',
            'ł' => 'l',
            'ñ' | 'ń' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ś' => 's',
            'ş' => 's',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' => 'z',
            'ğ' => 'g',
            'ţ' => 't',
            c => c,
        })
        .collect()
}

pub(crate) const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
pub(crate) const THIRD_PARTY: &str = include_str!("../../../THIRD-PARTY.md");
pub(crate) const GEIST_OFL: &str = include_str!("../assets/fonts/OFL.txt");

/// CHANGELOG → (título, cuerpo) por versión, la más nueva primero.
/// «## [0.4.1] — 2026-12-11» se muestra como «0.4.1 · 2026-12-11».
pub(crate) fn changelog_sections(md: &str) -> Vec<(String, &str)> {
    let mut out = Vec::new();
    let mut rest = md;
    while let Some(i) = rest.find("\n## [") {
        let block = &rest[i + 1..];
        let end = block[3..].find("\n## ").map_or(block.len(), |j| j + 3);
        let (head, body) = block[..end].split_once('\n').unwrap_or((&block[..end], ""));
        // trim_end: un checkout de Windows con autocrlf deja «\r» al final.
        let title = head
            .trim_end()
            .trim_start_matches("## ")
            .replace(['[', ']'], "")
            .replace(" — ", " · ");
        out.push((title, body.trim()));
        rest = &block[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changelog_starts_with_this_version() {
        fn version(title: &str) -> &str {
            title.split_once(" · ").map_or(title, |(v, _)| v)
        }
        let secs = changelog_sections(CHANGELOG);
        assert!(secs.len() >= 5, "una sección por versión");
        assert_eq!(
            version(&secs[0].0),
            cometa_core::VERSION,
            "falta la entrada de {} en CHANGELOG.md: {}",
            cometa_core::VERSION,
            secs[0].0
        );
        assert_eq!(
            secs.iter()
                .filter(|(title, _)| version(title) == cometa_core::VERSION)
                .count(),
            1
        );
        let preview = changelog_sections("# C\n\n## [1.1.0-alpha.10] — Unreleased\r\n- a\r\n");
        assert_eq!(version(&preview[0].0), "1.1.0-alpha.10");
        assert_ne!(version(&preview[0].0), "1.1.0-alpha.1");
        assert_ne!(version(&preview[0].0), "1.1.0");
        assert!(secs.iter().all(|(t, b)| !t.contains('[') && !b.is_empty()));
        let two = changelog_sections("# C\n\n## [0.2.0] — hoy\n- b\n\n## [0.1.0]\n- a\n");
        assert_eq!(
            two,
            vec![
                ("0.2.0 · hoy".to_string(), "- b"),
                ("0.1.0".to_string(), "- a")
            ]
        );
    }

    #[test]
    fn fold_ignores_accents_and_case() {
        assert_eq!(fold("Batería vídeo"), "bateria video");
        assert_eq!(fold("Vi\u{301}deo Łódź Œil"), "video lodz oeil");
        assert_eq!(fold("Straße Öl Çağrı"), "strasse ol cagri");
        assert!(fold("vídeo captura").contains(&fold("video")));
    }

    /// La tecla F de cada pestaña es su POSICIÓN EN LA NAV. Este test existe
    /// porque antes la nav se pintaba con NAV y las teclas salían de ALL:
    /// F5 abría REPLAY mientras el botón de F5 decía MANDO.
    #[test]
    fn fkeys_follow_the_visual_nav() {
        for (n, tab) in Tab::NAV.iter().enumerate() {
            assert_eq!(
                Tab::from_fkey((n + 1) as u8),
                *tab,
                "la posición {} de la nav debe ser F{}",
                n + 1,
                n + 1
            );
        }
        assert_eq!(Tab::from_fkey(0), Tab::Connection);
        assert_eq!(Tab::from_fkey(42), Tab::Settings);
        // Y ninguna pestaña se queda sin tecla.
        assert!(Tab::ALL
            .iter()
            .all(|t| Tab::NAV.contains(t) || *t == Tab::Autopilot));
    }
}
