use super::Operation;
use serde::{Deserialize, Serialize};

pub const EDITABLE: super::Operations = &[
    Operation::InspectStages,
    Operation::SelectStage,
    Operation::SetDpi,
];
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditBase {
    pub changed_seq: u64,
    pub config_token: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Inspect,
    Select { base: EditBase, index: u8 },
    Set { base: EditBase, value: u16 },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub base: EditBase,
    pub active: u8,
    pub stages: Vec<u16>,
    pub split: bool,
    pub max: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub profile: u8,
    pub stage: u8,
    pub axes: [u16; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Scalar(u16),
    Active(Reading),
}
impl From<u16> for Value {
    fn from(value: u16) -> Self {
        Self::Scalar(value)
    }
}
impl Value {
    pub fn summary(self) -> u16 {
        match self {
            Self::Scalar(v) => v,
            Self::Active(r) => r.axes[0],
        }
    }
}

impl Action {
    pub fn valid(&self) -> bool {
        !matches!(self, Self::Set { value: 0, .. })
            && self.base().is_none_or(|base| !base.config_token.is_empty())
    }
    pub fn matches(&self, current: u64) -> bool {
        self.base().is_none_or(|base| base.changed_seq == current)
    }

    pub fn operation(&self) -> Operation {
        match self {
            Self::Inspect => Operation::InspectStages,
            Self::Select { .. } => Operation::SelectStage,
            Self::Set { .. } => Operation::SetDpi,
        }
    }
    pub fn base(&self) -> Option<&EditBase> {
        match self {
            Self::Inspect => None,
            Self::Select { base, .. } | Self::Set { base, .. } => Some(base),
        }
    }
}
