pub fn parse(b: &[u8]) -> Option<Battery> {
    // HIDAPI strips the zero report ID on input.
    if b.len() != 64
        || b[..2] != [0xaa, 5]
        || b[4..7] != [56, 0, 0]
        || b[4..].iter().copied().fold(0u8, u8::wrapping_add) != b[3]
        || b[40] & 127 > 100
    {
        return None;
    }
    Some(Battery {
        level: b[40] & 127,
        charging: b[40] >= 128,
    })
}
pub struct Battery {
    pub level: u8,
    pub charging: bool,
}
pub const fn request() -> [u8; 65] {
    // GLW GetFuncConfig only. No device settings are written.
    let mut request = [0u8; 65];
    request[1] = 0x55;
    request[2] = 5;
    request[4] = 56;
    request[5] = 56;
    request
}
#[test]
fn validates_battery_reply() {
    let mut b = [0; 64];
    b[..5].copy_from_slice(&[170, 5, 0, 28, 56]);
    b[40] = 228;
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
