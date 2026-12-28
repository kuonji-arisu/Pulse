pub struct Status {
    pub level: u8,
    pub charging: bool,
    pub link: u8,
    pub dpi: u16,
}
pub fn parse(b: &[u8]) -> Option<Status> {
    if b.len() != 19 || b[0] != 7 || !matches!(b[7], 1 | 2) || b[8] > 100 {
        return None;
    }
    Some(Status {
        level: b[8],
        charging: b[7] == 2,
        link: b[1] & 15,
        dpi: u16::from_le_bytes([b[3], b[4]]),
    })
}
#[test]
fn status_report() {
    let mut b = [
        7, 64, 1, 32, 3, 32, 3, 1, 48, 0, 6, 130, 0, 166, 70, 16, 0, 5, 192,
    ];
    let r = parse(&b).unwrap();
    assert_eq!((r.level, r.dpi), (48, 800));
    assert!(parse(&b[..18]).is_none());
    b[8] = 101;
    assert!(parse(&b).is_none());
}
