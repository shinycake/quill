//! Glass effects (Settings › Appearance › Glass effects): the stored choice
//! and the rule that turns it, with what the system reports, into the look
//! every window draws. Pure data and one pure function; the UI side is
//! `ui/glass` (docs/decisions/glass-effects.md).
#![deny(clippy::indexing_slicing)]

use serde::{Deserialize, Serialize};

/// What the person picked. An enum so a later look (a clearer glass) needs no
/// migration; `Solid` is the default, so files written before the switch
/// load unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    #[default]
    Solid,
    Glass,
}

/// How much of the app is glass (Settings › Appearance › Glass effects ›
/// Glassiness): a notched slider from a few touches to everything. Each
/// notch draws what the one before it does and one more group of surfaces
/// (the UI side maps every glass role to the notch that first draws it).
/// The default is `Overlays` (Idan's pick, 2026-12-11); files written
/// before the slider load with it too.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Glassiness {
    /// Small floating controls: the jump buttons, the date pill, the
    /// selected tab's capsule.
    Accents,
    /// And the controls and captions over photos and video (the viewer,
    /// stories, the video player, calls).
    Media,
    /// And menus, popovers, panels and toasts.
    #[default]
    Overlays,
    /// And the window's chrome: the chat list's bar (Classic) and the
    /// cards (Floating).
    Full,
}

impl Glassiness {
    /// The slider's notches, least glass first.
    pub const ALL: [Glassiness; 4] = [
        Glassiness::Accents,
        Glassiness::Media,
        Glassiness::Overlays,
        Glassiness::Full,
    ];

    /// The notch's place on the slider, from 0.
    pub fn notch(self) -> usize {
        match self {
            Glassiness::Accents => 0,
            Glassiness::Media => 1,
            Glassiness::Overlays => 2,
            Glassiness::Full => 3,
        }
    }

    /// The notch nearest a slider value (out of range lands on an end).
    pub fn from_notch(value: f32) -> Self {
        let last = Self::ALL.len().saturating_sub(1);
        let index = if value.is_nan() {
            last
        } else {
            (value.round().max(0.0) as usize).min(last)
        };
        Self::ALL.get(index).copied().unwrap_or_default()
    }

    /// Whether a surface that first turns to glass at `notch` is glass here.
    pub fn draws(self, notch: Glassiness) -> bool {
        self >= notch
    }

    /// The bit of this notch's group in [`GlassGroups`].
    const fn bit(self) -> u8 {
        match self {
            Glassiness::Accents => 1,
            Glassiness::Media => 2,
            Glassiness::Overlays => 4,
            Glassiness::Full => 8,
        }
    }
}

/// A set of glass groups, each named by the notch that first draws it
/// (Customize… under the Glassiness slider).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct GlassGroups(u8);

impl GlassGroups {
    /// Every group up to and including `notch`: what the notch draws.
    pub fn up_to(notch: Glassiness) -> Self {
        Glassiness::ALL
            .into_iter()
            .filter(|group| notch.draws(*group))
            .fold(Self::default(), |set, group| set.with(group, true))
    }

    pub fn has(self, group: Glassiness) -> bool {
        self.0 & group.bit() != 0
    }

    /// The set with `group` added (`on`) or taken out.
    pub fn with(self, group: Glassiness, on: bool) -> Self {
        match on {
            true => Self(self.0 | group.bit()),
            false => Self(self.0 & !group.bit()),
        }
    }

    fn list(self) -> Vec<Glassiness> {
        Glassiness::ALL
            .into_iter()
            .filter(|group| self.has(*group))
            .collect()
    }
}

/// Which surfaces are glass: a notch of the slider, or a mix picked one
/// group at a time that matches no notch. A mix that matches a notch is
/// stored as that notch ([`GlassCoverage::from_groups`]), so the slider
/// shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "StoredCoverage", into = "StoredCoverage")]
pub enum GlassCoverage {
    Notch(Glassiness),
    Custom(GlassGroups),
}

impl Default for GlassCoverage {
    fn default() -> Self {
        Self::Notch(Glassiness::default())
    }
}

/// The file's form: a notch's name, or `{"custom": [groups]}`.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredCoverage {
    Notch(Glassiness),
    Custom { custom: Vec<Glassiness> },
}

impl From<StoredCoverage> for GlassCoverage {
    fn from(stored: StoredCoverage) -> Self {
        match stored {
            StoredCoverage::Notch(notch) => Self::Notch(notch),
            StoredCoverage::Custom { custom } => Self::from_groups(
                custom
                    .into_iter()
                    .fold(GlassGroups::default(), |set, group| set.with(group, true)),
            ),
        }
    }
}

impl From<GlassCoverage> for StoredCoverage {
    fn from(coverage: GlassCoverage) -> Self {
        match coverage {
            GlassCoverage::Notch(notch) => Self::Notch(notch),
            GlassCoverage::Custom(groups) => Self::Custom {
                custom: groups.list(),
            },
        }
    }
}

impl GlassCoverage {
    /// `groups`, as the notch that draws exactly them when there is one.
    pub fn from_groups(groups: GlassGroups) -> Self {
        Glassiness::ALL
            .into_iter()
            .find(|notch| GlassGroups::up_to(*notch) == groups)
            .map_or(Self::Custom(groups), Self::Notch)
    }

    /// The groups drawn as glass.
    pub fn groups(self) -> GlassGroups {
        match self {
            Self::Notch(notch) => GlassGroups::up_to(notch),
            Self::Custom(groups) => groups,
        }
    }

    /// Whether `group` (named by the notch that first draws it) is glass.
    pub fn draws(self, group: Glassiness) -> bool {
        self.groups().has(group)
    }

    /// Where the slider's thumb sits: the notch, or for a mix the highest
    /// notch whose groups are all in it (the lowest when none is).
    pub fn slider_notch(self) -> Glassiness {
        match self {
            Self::Notch(notch) => notch,
            Self::Custom(groups) => Glassiness::ALL
                .into_iter()
                .rev()
                .find(|notch| {
                    let wanted = GlassGroups::up_to(*notch);
                    groups.0 & wanted.0 == wanted.0
                })
                .unwrap_or(Glassiness::Accents),
        }
    }

    /// `QUILL_DEMO_GLASSINESS`, for demos and captures: a notch
    /// (`accents`, `media`, `overlays`, `full`) or groups joined by `+`
    /// (`overlays+full`, a mix). It wins over the stored coverage.
    pub fn with_demo_override(self) -> Self {
        static VALUE: std::sync::OnceLock<Option<GlassCoverage>> = std::sync::OnceLock::new();
        VALUE
            .get_or_init(|| {
                std::env::var("QUILL_DEMO_GLASSINESS")
                    .ok()
                    .and_then(|value| Self::parse_demo(&value))
            })
            .unwrap_or(self)
    }

    fn parse_demo(value: &str) -> Option<Self> {
        let groups = value
            .split('+')
            .try_fold(GlassGroups::default(), |set, name| {
                serde_json::from_value::<Glassiness>(name.trim().into())
                    .ok()
                    .map(|group| set.with(group, true))
            })?;
        Some(match value.contains('+') {
            true => Self::from_groups(groups),
            false => Self::Notch(Glassiness::ALL.into_iter().rev().find(|g| groups.has(*g))?),
        })
    }

    /// A stored value that is not a coverage loads as the default,
    /// without failing the rest of the file it sits in.
    pub fn deserialize_or_default<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(serde_json::from_value(value).unwrap_or_default())
    }
}

/// Why a window draws the solid look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolidReason {
    /// The switch is off.
    Off,
    /// The system's Reduce Transparency (macOS) or Transparency effects off
    /// (Windows).
    ReduceTransparency,
    /// Quill's high-contrast theme, or the system's Increase Contrast.
    HighContrast,
    /// The battery saver or Low Power Mode with "Save Power on Low Battery"
    /// on, or the system running hot.
    SavingPower,
    /// The window renders on a software adapter.
    Unsupported,
}

/// Whether glass moves (rim light leaning to the pointer, the selection
/// sliding) or holds still for Reduce Motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Full,
    Still,
}

/// What every window draws: today's solid surfaces, with the reason, or
/// glass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassLook {
    Solid(SolidReason),
    Glass(Motion),
}

impl GlassLook {
    pub fn is_glass(self) -> bool {
        matches!(self, GlassLook::Glass(_))
    }
}

/// `QUILL_GLASS`, for demos and tests: `off` is the switch off, `on` the
/// switch on, `force` the switch on with the software-adapter row skipped
/// (so CI can capture glass on lavapipe and WARP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassOverride {
    Off,
    On,
    Force,
}

impl GlassOverride {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "0" => Some(Self::Off),
            "on" | "1" => Some(Self::On),
            "force" => Some(Self::Force),
            _ => None,
        }
    }

    /// The override in the environment, if any.
    pub fn from_env() -> Option<Self> {
        std::env::var("QUILL_GLASS")
            .ok()
            .and_then(|value| Self::parse(&value))
    }
}

/// What the system reports. A probe that has not answered counts as "no
/// reduction", as the motion probe does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Readings {
    /// System Reduce Transparency / Transparency effects off.
    pub reduce_transparency: bool,
    /// System Increase Contrast.
    pub increase_contrast: bool,
    /// Quill's own high-contrast theme.
    pub high_contrast_theme: bool,
    /// Every power-saving flag is forced (`battery_saving::forcing`).
    pub saving_power: bool,
    /// The window's GPU is a software rasterizer.
    pub software_adapter: bool,
    /// System or Quill reduced motion.
    pub reduce_motion: bool,
}

/// The look, from the stored choice, the readings and the override. The
/// first matching row wins (the table in docs/decisions/glass-effects.md).
pub fn resolve(
    material: Material,
    readings: Readings,
    overridden: Option<GlassOverride>,
) -> GlassLook {
    let switch_on = match overridden {
        Some(GlassOverride::Off) => false,
        Some(GlassOverride::On | GlassOverride::Force) => true,
        None => material == Material::Glass,
    };
    if !switch_on {
        return GlassLook::Solid(SolidReason::Off);
    }
    if readings.reduce_transparency {
        return GlassLook::Solid(SolidReason::ReduceTransparency);
    }
    if readings.high_contrast_theme || readings.increase_contrast {
        return GlassLook::Solid(SolidReason::HighContrast);
    }
    if readings.saving_power {
        return GlassLook::Solid(SolidReason::SavingPower);
    }
    if readings.software_adapter && overridden != Some(GlassOverride::Force) {
        return GlassLook::Solid(SolidReason::Unsupported);
    }
    if readings.reduce_motion {
        GlassLook::Glass(Motion::Still)
    } else {
        GlassLook::Glass(Motion::Full)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAR: Readings = Readings {
        reduce_transparency: false,
        increase_contrast: false,
        high_contrast_theme: false,
        saving_power: false,
        software_adapter: false,
        reduce_motion: false,
    };

    fn on(readings: Readings) -> GlassLook {
        resolve(Material::Glass, readings, None)
    }

    #[test]
    fn the_switch_off_is_solid_whatever_the_system_says() {
        assert_eq!(
            resolve(Material::Solid, CLEAR, None),
            GlassLook::Solid(SolidReason::Off)
        );
        let everything = Readings {
            reduce_transparency: true,
            saving_power: true,
            ..CLEAR
        };
        assert_eq!(
            resolve(Material::Solid, everything, None),
            GlassLook::Solid(SolidReason::Off)
        );
    }

    #[test]
    fn each_reading_pauses_glass_with_its_own_reason() {
        let cases = [
            (
                Readings {
                    reduce_transparency: true,
                    ..CLEAR
                },
                SolidReason::ReduceTransparency,
            ),
            (
                Readings {
                    high_contrast_theme: true,
                    ..CLEAR
                },
                SolidReason::HighContrast,
            ),
            (
                Readings {
                    increase_contrast: true,
                    ..CLEAR
                },
                SolidReason::HighContrast,
            ),
            (
                Readings {
                    saving_power: true,
                    ..CLEAR
                },
                SolidReason::SavingPower,
            ),
            (
                Readings {
                    software_adapter: true,
                    ..CLEAR
                },
                SolidReason::Unsupported,
            ),
        ];
        for (readings, reason) in cases {
            assert_eq!(on(readings), GlassLook::Solid(reason), "{readings:?}");
        }
    }

    #[test]
    fn the_first_matching_row_wins() {
        let all = Readings {
            reduce_transparency: true,
            increase_contrast: true,
            saving_power: true,
            software_adapter: true,
            reduce_motion: true,
            ..CLEAR
        };
        assert_eq!(on(all), GlassLook::Solid(SolidReason::ReduceTransparency));
        let contrast_and_power = Readings {
            high_contrast_theme: true,
            saving_power: true,
            ..CLEAR
        };
        assert_eq!(
            on(contrast_and_power),
            GlassLook::Solid(SolidReason::HighContrast)
        );
    }

    #[test]
    fn reduce_motion_keeps_glass_but_holds_it_still() {
        assert_eq!(on(CLEAR), GlassLook::Glass(Motion::Full));
        let still = Readings {
            reduce_motion: true,
            ..CLEAR
        };
        assert_eq!(on(still), GlassLook::Glass(Motion::Still));
    }

    #[test]
    fn the_override_sets_the_switch_and_force_skips_only_the_adapter_row() {
        assert_eq!(
            resolve(Material::Glass, CLEAR, Some(GlassOverride::Off)),
            GlassLook::Solid(SolidReason::Off)
        );
        assert_eq!(
            resolve(Material::Solid, CLEAR, Some(GlassOverride::On)),
            GlassLook::Glass(Motion::Full)
        );
        let software = Readings {
            software_adapter: true,
            ..CLEAR
        };
        assert_eq!(
            resolve(Material::Solid, software, Some(GlassOverride::On)),
            GlassLook::Solid(SolidReason::Unsupported)
        );
        assert_eq!(
            resolve(Material::Solid, software, Some(GlassOverride::Force)),
            GlassLook::Glass(Motion::Full)
        );
        let saving = Readings {
            saving_power: true,
            ..CLEAR
        };
        assert_eq!(
            resolve(Material::Solid, saving, Some(GlassOverride::Force)),
            GlassLook::Solid(SolidReason::SavingPower)
        );
    }

    #[test]
    fn the_override_parses_its_three_words() {
        assert_eq!(GlassOverride::parse("off"), Some(GlassOverride::Off));
        assert_eq!(GlassOverride::parse(" ON "), Some(GlassOverride::On));
        assert_eq!(GlassOverride::parse("force"), Some(GlassOverride::Force));
        assert_eq!(GlassOverride::parse("maybe"), None);
    }

    #[test]
    fn the_stored_choice_defaults_to_solid_and_round_trips() {
        assert_eq!(Material::default(), Material::Solid);
        let json = serde_json::to_string(&Material::Glass).unwrap_or_default();
        assert_eq!(json, "\"glass\"");
        let back: Material = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, Material::Glass);
    }

    #[test]
    fn glassiness_notches_grow_and_default_to_overlays() {
        assert!(Glassiness::Accents.draws(Glassiness::Accents));
        assert!(!Glassiness::Accents.draws(Glassiness::Media));
        assert!(Glassiness::Full.draws(Glassiness::Overlays));
        for (ix, level) in Glassiness::ALL.into_iter().enumerate() {
            assert_eq!(level.notch(), ix);
            assert_eq!(Glassiness::from_notch(ix as f32), level);
        }
        assert_eq!(Glassiness::from_notch(-3.0), Glassiness::Accents);
        assert_eq!(Glassiness::from_notch(1.4), Glassiness::Media);
        assert_eq!(Glassiness::from_notch(9.0), Glassiness::Full);
        assert_eq!(Glassiness::from_notch(f32::NAN), Glassiness::Full);
        assert_eq!(Glassiness::default(), Glassiness::Overlays);
        let json = serde_json::to_string(&Glassiness::Overlays).unwrap_or_default();
        assert_eq!(json, "\"overlays\"");
    }

    #[test]
    fn a_mix_that_matches_a_notch_is_that_notch() {
        let menus = GlassGroups::up_to(Glassiness::Overlays);
        assert_eq!(
            GlassCoverage::from_groups(menus),
            GlassCoverage::Notch(Glassiness::Overlays)
        );
        let odd = GlassGroups::default()
            .with(Glassiness::Overlays, true)
            .with(Glassiness::Full, true);
        assert_eq!(GlassCoverage::from_groups(odd), GlassCoverage::Custom(odd));
        assert!(GlassCoverage::Custom(odd).draws(Glassiness::Full));
        assert!(!GlassCoverage::Custom(odd).draws(Glassiness::Accents));
        assert_eq!(
            GlassCoverage::Custom(odd).slider_notch(),
            Glassiness::Accents
        );
        let most = GlassGroups::up_to(Glassiness::Media).with(Glassiness::Full, true);
        assert_eq!(
            GlassCoverage::Custom(most).slider_notch(),
            Glassiness::Media
        );
        assert_eq!(
            GlassCoverage::parse_demo("media"),
            Some(GlassCoverage::Notch(Glassiness::Media))
        );
        assert_eq!(
            GlassCoverage::parse_demo("overlays+full"),
            Some(GlassCoverage::Custom(odd))
        );
        assert_eq!(GlassCoverage::parse_demo("glassy"), None);
    }

    #[test]
    fn coverage_round_trips_and_bad_values_load_as_the_default() {
        for coverage in [
            GlassCoverage::Notch(Glassiness::Full),
            GlassCoverage::Custom(GlassGroups::default().with(Glassiness::Media, true)),
            GlassCoverage::Custom(GlassGroups::default()),
        ] {
            let json = serde_json::to_string(&coverage).unwrap_or_default();
            let back: GlassCoverage = serde_json::from_str(&json).unwrap_or_default();
            assert_eq!(back, coverage, "{json}");
        }
        assert_eq!(
            serde_json::to_string(&GlassCoverage::Notch(Glassiness::Media)).unwrap_or_default(),
            "\"media\""
        );
        // A hand-written custom list that matches a notch loads as it.
        let notch: GlassCoverage =
            serde_json::from_str(r#"{"custom":["accents","media"]}"#).unwrap_or_default();
        assert_eq!(notch, GlassCoverage::Notch(Glassiness::Media));
        #[derive(Deserialize)]
        struct File {
            #[serde(default, deserialize_with = "GlassCoverage::deserialize_or_default")]
            glassiness: GlassCoverage,
        }
        let file: Option<File> = serde_json::from_str(r#"{"glassiness": 7}"#).ok();
        assert_eq!(
            file.map(|file| file.glassiness),
            Some(GlassCoverage::default())
        );
    }
}
