use crate::features::lighting::Lighting;
type Packet = [u8; 65];

fn frame(cmd: u8, offset: u16, len: u8) -> Packet {
    let mut p = [0; 65];
    p[1] = 0x55;
    p[2] = cmd;
    p[5] = len;
    p[6..8].copy_from_slice(&offset.to_le_bytes());
    p[4] = checksum(&p[5..]);
    p
}
fn checksum(b: &[u8]) -> u8 {
    b.iter().copied().fold(0, u8::wrapping_add)
}
pub fn matches(req: &Packet, b: &[u8]) -> bool {
    b.len() == 64 && b[0] == 0xaa && b[1] == req[2] && b[5..7] == req[6..8] && b[4] <= req[5]
}
fn read(exchange: &mut crate::acquisition::Exchange<'_>, cmd: u8, offset: u16) -> Option<Vec<u8>> {
    let req = frame(cmd, offset, 56);
    let b = exchange(&req, &|b| {
        matches(&req, b) && b[4] == 56 && checksum(&b[4..]) == b[3]
    })?;
    Some(b[8..].to_vec())
}
pub fn profile(exchange: &mut crate::acquisition::Exchange<'_>) -> Option<u8> {
    let b = read(exchange, 4, 0)?;
    let mut order: [u8; 4] = b[2..6].try_into().ok()?;
    order.sort_unstable();
    if order != [0, 1, 2, 3] || b[0] >= b[1] || b[1] > 4 {
        return None;
    }
    Some(b[2 + b[0] as usize])
}

pub struct Config {
    pub raw: Vec<u8>,
    pub lighting: Lighting,
    pub level: u8,
    pub charging: bool,
}
pub fn config(exchange: &mut crate::acquisition::Exchange<'_>, profile: u8) -> Option<Config> {
    let raw = read(exchange, 5, 64 * u16::from(profile))?;
    let level = raw[32] & 127;
    if level > 100 {
        return None;
    }
    Some(Config {
        lighting: Lighting {
            profile,
            effects: [raw[8], raw[24]],
            backlight: raw[9],
            indicator: raw[25],
        },
        level,
        charging: raw[32] >= 128,
        raw,
    })
}
impl Config {
    pub fn valid_lighting(&self) -> bool {
        self.lighting.backlight <= 100 && self.lighting.indicator <= 100
    }
    // The first effect selects the remembered level even though the patch starts at byte 9.
    pub fn same_lighting_region(&self, other: &Self) -> bool {
        self.raw[8..26] == other.raw[8..26]
    }
    pub fn brightness_packet(&self, target: Lighting) -> Packet {
        // One bounded GLW patch. Copy the bytes between the two brightness fields unchanged.
        let mut p = frame(6, 64 * u16::from(self.lighting.profile) + 9, 17);
        p[9..26].copy_from_slice(&self.raw[9..26]);
        p[9] = target.backlight;
        p[25] = target.indicator;
        p[4] = checksum(&p[5..]);
        p
    }
}
#[test]
fn validates_battery_reply() {
    let mut b = [0; 64];
    b[..5].copy_from_slice(&[170, 5, 0, 28, 56]);
    b[40] = 228;
    let parse = |b: &[u8]| config(&mut |_, accept| accept(b).then(|| b.to_vec()), 0);
    let r = parse(&b).unwrap();
    assert!(r.charging);
    assert_eq!(r.level, 100);
    b[40] = 229;
    b[3] = 29;
    assert!(parse(&b).is_none());
    b[40] = 228;
    b[3] = 28;
    b[20] = 1;
    assert!(parse(&b).is_none());
    assert!(parse(&b[..40]).is_none());
}

#[cfg(test)]
pub fn base_reply() -> [u8; 64] {
    let mut b = [0; 64];
    b[..14].copy_from_slice(&[170, 4, 0, 65, 56, 0, 0, 0, 0, 3, 0, 1, 2, 3]);
    b
}
