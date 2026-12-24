use crate::error::ProtoError;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// Privacy classification for sensory and context payloads.
///
/// `Sensitive` and `SoulSecret` default to local-only Fail-Closed
/// (`allows_remote_egress() == false`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyClass {
    Public,
    Standard,
    Sensitive,
    SoulSecret,
}

impl PrivacyClass {
    /// Returns `true` only for `Public` and `Standard`.
    /// `Sensitive` and `SoulSecret` are Fail-Closed local-only.
    pub const fn allows_remote_egress(&self) -> bool {
        matches!(self, Self::Public | Self::Standard)
    }

    /// Returns `true` when this class must never leave the local host.
    pub const fn is_local_only(&self) -> bool {
        !self.allows_remote_egress()
    }
}

/// High-level sensory dimension across all 7 century-scale human-AI modalities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensoryDimension {
    Vision,
    Audio,
    Motor,
    Physio,
    Chem,
    Bci,
    Ambient,
    Custom,
}

/// Canonical modality URI covering all 7 sensory dimensions plus extensible `Custom(String)`.
///
/// Serializes and deserializes as a canonical URI string such as `sensory://vision/gaze`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ModalityUri {
    // 1. Vision
    VisionScreen,
    VisionGaze,
    VisionCamera,
    // 2. Audio
    AudioVoice,
    AudioSubvocalization,
    AudioAmbient,
    // 3. Motor
    MotorHid,
    MotorSemg,
    // 4. Physiology
    PhysioHrv,
    PhysioEda,
    // 5. Chemosensory
    ChemOlfactory,
    ChemGustatory,
    // 6. Brain-Computer Interface
    BciEeg,
    // 7. Ambient / Spatial RF
    AmbientUwb,
    AmbientMmwave,
    // Extensible future modality
    Custom(String),
}

impl ModalityUri {
    /// Returns the canonical URI string representation (e.g. `sensory://vision/gaze`).
    pub fn as_uri(&self) -> &str {
        match self {
            Self::VisionScreen => "sensory://vision/screen",
            Self::VisionGaze => "sensory://vision/gaze",
            Self::VisionCamera => "sensory://vision/camera",
            Self::AudioVoice => "sensory://audio/voice",
            Self::AudioSubvocalization => "sensory://audio/subvocalization",
            Self::AudioAmbient => "sensory://audio/ambient",
            Self::MotorHid => "sensory://motor/hid",
            Self::MotorSemg => "sensory://motor/semg",
            Self::PhysioHrv => "sensory://physio/hrv",
            Self::PhysioEda => "sensory://physio/eda",
            Self::ChemOlfactory => "sensory://chem/olfactory",
            Self::ChemGustatory => "sensory://chem/gustatory",
            Self::BciEeg => "sensory://bci/eeg",
            Self::AmbientUwb => "sensory://ambient/uwb",
            Self::AmbientMmwave => "sensory://ambient/mmwave",
            Self::Custom(s) => s.as_str(),
        }
    }

    /// Returns the sensory dimension for this modality URI.
    pub fn dimension(&self) -> SensoryDimension {
        match self {
            Self::VisionScreen | Self::VisionGaze | Self::VisionCamera => SensoryDimension::Vision,
            Self::AudioVoice | Self::AudioSubvocalization | Self::AudioAmbient => {
                SensoryDimension::Audio
            }
            Self::MotorHid | Self::MotorSemg => SensoryDimension::Motor,
            Self::PhysioHrv | Self::PhysioEda => SensoryDimension::Physio,
            Self::ChemOlfactory | Self::ChemGustatory => SensoryDimension::Chem,
            Self::BciEeg => SensoryDimension::Bci,
            Self::AmbientUwb | Self::AmbientMmwave => SensoryDimension::Ambient,
            Self::Custom(uri) => {
                if let Some(rest) = uri.strip_prefix("sensory://") {
                    match rest.split('/').next().unwrap_or("") {
                        "vision" => SensoryDimension::Vision,
                        "audio" => SensoryDimension::Audio,
                        "motor" => SensoryDimension::Motor,
                        "physio" => SensoryDimension::Physio,
                        "chem" => SensoryDimension::Chem,
                        "bci" => SensoryDimension::Bci,
                        "ambient" => SensoryDimension::Ambient,
                        _ => SensoryDimension::Custom,
                    }
                } else {
                    SensoryDimension::Custom
                }
            }
        }
    }

    /// Validates that the URI is non-empty and follows `sensory://<dimension>/<channel>` format.
    pub fn validate(&self) -> Result<(), ProtoError> {
        let uri = self.as_uri();
        if uri.trim().is_empty() || uri.chars().any(char::is_whitespace) {
            return Err(ProtoError::InvalidModalityUri(uri.to_string()));
        }
        let Some(rest) = uri.strip_prefix("sensory://") else {
            return Err(ProtoError::InvalidModalityUri(uri.to_string()));
        };
        let mut parts = rest.split('/');
        let dim = parts.next().unwrap_or("");
        let channel = parts.next().unwrap_or("");
        if dim.is_empty() || channel.is_empty() {
            return Err(ProtoError::InvalidModalityUri(uri.to_string()));
        }
        if rest.split('/').any(str::is_empty) {
            return Err(ProtoError::InvalidModalityUri(uri.to_string()));
        }
        Ok(())
    }
}

impl fmt::Display for ModalityUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_uri())
    }
}

impl FromStr for ModalityUri {
    type Err = ProtoError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let parsed = match s {
            "sensory://vision/screen" => Self::VisionScreen,
            "sensory://vision/gaze" => Self::VisionGaze,
            "sensory://vision/camera" => Self::VisionCamera,
            "sensory://audio/voice" => Self::AudioVoice,
            "sensory://audio/subvocalization" => Self::AudioSubvocalization,
            "sensory://audio/ambient" => Self::AudioAmbient,
            "sensory://motor/hid" => Self::MotorHid,
            "sensory://motor/semg" => Self::MotorSemg,
            "sensory://physio/hrv" => Self::PhysioHrv,
            "sensory://physio/eda" => Self::PhysioEda,
            "sensory://chem/olfactory" => Self::ChemOlfactory,
            "sensory://chem/gustatory" => Self::ChemGustatory,
            "sensory://bci/eeg" => Self::BciEeg,
            "sensory://ambient/uwb" => Self::AmbientUwb,
            "sensory://ambient/mmwave" => Self::AmbientMmwave,
            other => Self::Custom(other.to_string()),
        };
        parsed.validate()?;
        Ok(parsed)
    }
}

impl Serialize for ModalityUri {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_uri())
    }
}

impl<'de> Deserialize<'de> for ModalityUri {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        let parsed = match raw.as_str() {
            "sensory://vision/screen" => Self::VisionScreen,
            "sensory://vision/gaze" => Self::VisionGaze,
            "sensory://vision/camera" => Self::VisionCamera,
            "sensory://audio/voice" => Self::AudioVoice,
            "sensory://audio/subvocalization" => Self::AudioSubvocalization,
            "sensory://audio/ambient" => Self::AudioAmbient,
            "sensory://motor/hid" => Self::MotorHid,
            "sensory://motor/semg" => Self::MotorSemg,
            "sensory://physio/hrv" => Self::PhysioHrv,
            "sensory://physio/eda" => Self::PhysioEda,
            "sensory://chem/olfactory" => Self::ChemOlfactory,
            "sensory://chem/gustatory" => Self::ChemGustatory,
            "sensory://bci/eeg" => Self::BciEeg,
            "sensory://ambient/uwb" => Self::AmbientUwb,
            "sensory://ambient/mmwave" => Self::AmbientMmwave,
            _ => Self::Custom(raw),
        };
        Ok(parsed)
    }
}

/// Spatial coordinate anchor for sensory perceptions and projected overlays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "frame", rename_all = "snake_case")]
pub enum SpatialAnchor {
    None,
    Screen2D {
        display_id: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    WindowRelative {
        window_id: u64,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    World3D {
        x: f64,
        y: f64,
        z: f64,
        qx: f64,
        qy: f64,
        qz: f64,
        qw: f64,
    },
}

impl SpatialAnchor {
    pub fn validate(&self) -> Result<(), ProtoError> {
        let all_finite = match *self {
            Self::None => true,
            Self::Screen2D {
                x,
                y,
                width,
                height,
                ..
            }
            | Self::WindowRelative {
                x,
                y,
                width,
                height,
                ..
            } => {
                x.is_finite()
                    && y.is_finite()
                    && width.is_finite()
                    && height.is_finite()
                    && width >= 0.0
                    && height >= 0.0
            }
            Self::World3D {
                x,
                y,
                z,
                qx,
                qy,
                qz,
                qw,
            } => {
                x.is_finite()
                    && y.is_finite()
                    && z.is_finite()
                    && qx.is_finite()
                    && qy.is_finite()
                    && qz.is_finite()
                    && qw.is_finite()
            }
        };
        if !all_finite {
            return Err(ProtoError::InvalidSpatialAnchor);
        }
        Ok(())
    }
}

/// 6-tuple century-scale sensory envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensoryEnvelope {
    pub t_mono_ns: u64,
    pub modality_uri: ModalityUri,
    pub spatial_anchor: SpatialAnchor,
    pub confidence: f32,
    pub payload: serde_json::Value,
    pub privacy_class: PrivacyClass,
}

impl SensoryEnvelope {
    /// Validates modality URI, spatial anchor, and confidence (`0.0..=1.0`).
    pub fn validate(&self) -> Result<(), ProtoError> {
        self.modality_uri.validate()?;
        self.spatial_anchor.validate()?;
        if !self.confidence.is_finite() || !(0.0..=1.0).contains(&self.confidence) {
            return Err(ProtoError::InvalidConfidence(self.confidence));
        }
        Ok(())
    }

    /// Validates the envelope and enforces Fail-Closed egress rules for remote transport.
    pub fn validate_for_egress(&self, is_remote: bool) -> Result<(), ProtoError> {
        self.validate()?;
        if is_remote && !self.privacy_class.allows_remote_egress() {
            return Err(ProtoError::RemoteEgressForbidden {
                privacy_class: self.privacy_class,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn privacy_class_fail_closed_defaults() {
        assert!(PrivacyClass::Public.allows_remote_egress());
        assert!(PrivacyClass::Standard.allows_remote_egress());
        assert!(!PrivacyClass::Sensitive.allows_remote_egress());
        assert!(!PrivacyClass::SoulSecret.allows_remote_egress());
        assert!(PrivacyClass::Sensitive.is_local_only());
        assert!(PrivacyClass::SoulSecret.is_local_only());
    }

    #[test]
    fn modality_uri_covers_all_seven_dimensions_and_custom() {
        let cases = [
            (
                ModalityUri::VisionGaze,
                "sensory://vision/gaze",
                SensoryDimension::Vision,
            ),
            (
                ModalityUri::AudioSubvocalization,
                "sensory://audio/subvocalization",
                SensoryDimension::Audio,
            ),
            (
                ModalityUri::MotorSemg,
                "sensory://motor/semg",
                SensoryDimension::Motor,
            ),
            (
                ModalityUri::PhysioHrv,
                "sensory://physio/hrv",
                SensoryDimension::Physio,
            ),
            (
                ModalityUri::ChemOlfactory,
                "sensory://chem/olfactory",
                SensoryDimension::Chem,
            ),
            (
                ModalityUri::BciEeg,
                "sensory://bci/eeg",
                SensoryDimension::Bci,
            ),
            (
                ModalityUri::AmbientUwb,
                "sensory://ambient/uwb",
                SensoryDimension::Ambient,
            ),
            (
                ModalityUri::Custom("sensory://tactile/haptic_glove".to_string()),
                "sensory://tactile/haptic_glove",
                SensoryDimension::Custom,
            ),
        ];

        for (uri, expected_str, expected_dim) in cases {
            assert_eq!(uri.as_uri(), expected_str);
            assert_eq!(uri.dimension(), expected_dim);
            uri.validate().expect("valid URI");
            let encoded = serde_json::to_string(&uri).expect("serialize");
            assert_eq!(encoded, format!("\"{expected_str}\""));
            let decoded: ModalityUri = serde_json::from_str(&encoded).expect("deserialize");
            assert_eq!(decoded, uri);
        }
    }

    #[test]
    fn sensory_envelope_rejects_bad_confidence_uri_and_remote_soul_secret() {
        let mut env = SensoryEnvelope {
            t_mono_ns: 1_000,
            modality_uri: ModalityUri::BciEeg,
            spatial_anchor: SpatialAnchor::None,
            confidence: 0.92,
            payload: json!({"alpha_uv": 12.4}),
            privacy_class: PrivacyClass::SoulSecret,
        };
        assert!(env.validate().is_ok());
        assert!(env.validate_for_egress(false).is_ok());
        assert_eq!(
            env.validate_for_egress(true).unwrap_err().code(),
            "REMOTE_EGRESS_FORBIDDEN"
        );

        env.confidence = 1.5;
        assert_eq!(env.validate().unwrap_err().code(), "INVALID_CONFIDENCE");

        env.confidence = f32::NAN;
        assert_eq!(env.validate().unwrap_err().code(), "INVALID_CONFIDENCE");

        env.confidence = 0.5;
        env.modality_uri = ModalityUri::Custom(String::new());
        assert_eq!(env.validate().unwrap_err().code(), "INVALID_MODALITY_URI");

        env.modality_uri = ModalityUri::Custom("http://vision/gaze".to_string());
        assert_eq!(env.validate().unwrap_err().code(), "INVALID_MODALITY_URI");
    }
}
