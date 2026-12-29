use super::{Operation, Operations};
use serde::{Deserialize, Serialize};

pub const OPERATIONS: Operations = &[Operation::SetLight];

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct Lighting {
    pub profile: u8,
    #[serde(skip)]
    pub effects: [u8; 2],
    pub backlight: u8,
    pub indicator: u8,
}

#[derive(Default)]
pub struct BrightnessMemory([std::collections::HashMap<(u8, u8), u8>; 2]);
impl BrightnessMemory {
    pub fn remember(&mut self, value: Lighting) {
        for (zone, level) in [value.backlight, value.indicator].into_iter().enumerate() {
            if level > 0 {
                self.0[zone].insert((value.profile, value.effects[zone]), level);
            }
        }
    }
}
impl Lighting {
    pub fn target(self, enabled: bool, memory: &BrightnessMemory) -> Self {
        let level = |zone: usize, current: u8| {
            if !enabled {
                0
            } else if current > 0 {
                current
            } else {
                memory.0[zone]
                    .get(&(self.profile, self.effects[zone]))
                    .copied()
                    .unwrap_or(100)
            }
        };
        Self {
            backlight: level(0, self.backlight),
            indicator: level(1, self.indicator),
            ..self
        }
    }
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    #[serde(flatten)]
    pub lighting: Lighting,
    pub changed_seq: u64,
}
impl From<Lighting> for Confirmation {
    fn from(lighting: Lighting) -> Self {
        Self {
            lighting,
            changed_seq: 0,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Toggle {
    pub enabled: bool,
    pub changed_seq: u64,
}

#[test]
fn brightness_is_independent_per_zone_effect_and_profile() {
    let mut memory = BrightnessMemory::default();
    let off = Lighting {
        profile: 0,
        effects: [1, 1],
        backlight: 0,
        indicator: 0,
    };
    let on = off.target(true, &memory);
    assert_eq!((on.backlight, on.indicator), (100, 100));
    memory.remember(Lighting {
        backlight: 31,
        ..off
    });
    memory.remember(Lighting {
        indicator: 72,
        ..off
    });
    memory.remember(off);
    let saved = off.target(true, &memory);
    assert_eq!((saved.backlight, saved.indicator), (31, 72));
    assert_eq!(saved.target(false, &memory), off);
    let changed = Lighting {
        effects: [2, 1],
        ..off
    }
    .target(true, &memory);
    assert_eq!((changed.backlight, changed.indicator), (100, 72));
    assert_eq!(
        Lighting { profile: 1, ..off }
            .target(true, &memory)
            .indicator,
        100
    );
}
