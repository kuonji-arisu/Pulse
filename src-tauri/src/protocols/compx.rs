//! CompX input/output report 8. Only read commands are exposed.
use crate::acquisition::Exchange;

pub const SIZE: usize = 17;
fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().copied().fold(0, u8::wrapping_add)
}
fn read(exchange: &mut Exchange<'_>, command: u8, minimum: u8) -> Option<Vec<u8>> {
    let mut request = [0; SIZE];
    request[0] = 8;
    request[1] = command;
    request[16] = 0x55u8.wrapping_sub(sum(&request[..16]));
    exchange(&request, &|r| {
        r.len() == SIZE
            && r[..5] == request[..5]
            && (minimum..=10).contains(&r[5])
            && r != request
            && sum(r) == 0x55
    })
}

pub fn online(exchange: &mut Exchange<'_>) -> Option<bool> {
    match read(exchange, 3, 1)?[6] {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub fn model(exchange: &mut Exchange<'_>) -> Option<(u8, u8)> {
    let r = read(exchange, 0x10, 2)?;
    Some((r[6], r[7]))
}

pub fn battery(exchange: &mut Exchange<'_>) -> Option<(u8, bool)> {
    let r = read(exchange, 4, 2)?;
    (r[6] <= 100 && r[7] <= 1).then_some((r[6], r[7] == 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_me5_8k_reference_frames() {
        // Published CompX captures from BatteryHub, not F1 hardware.
        let status = [
            8, 3, 0, 0, 0, 1, 1, 0x51, 0x48, 0x4a, 0, 0, 0, 0, 0, 0, 0x65,
        ];
        let power = [8, 4, 0, 0, 0, 2, 30, 0, 0x0e, 0x88, 0, 0, 0, 0, 0, 0, 0x93];
        assert_eq!(
            online(&mut |_, accept| accept(&status).then(|| status.to_vec())),
            Some(true)
        );
        assert_eq!(
            battery(&mut |_, accept| accept(&power).then(|| power.to_vec())),
            Some((30, false))
        );
    }
    #[test]
    fn rejects_invalid_power_without_inventing_a_low_battery() {
        let read = |bytes: &[u8]| battery(&mut |_, accept| accept(bytes).then(|| bytes.to_vec()));
        let valid = [8, 4, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x47];
        assert_eq!(read(&valid), Some((0, false)));
        assert_eq!(read(&valid[..16]), None);
        for (offset, value) in [
            (0, 7),
            (1, 3),
            (2, 1),
            (3, 1),
            (5, 0),
            (5, 1),
            (5, 11),
            (6, 101),
            (7, 2),
            (16, 0),
        ] {
            let mut r = valid;
            r[offset] = value;
            if offset != 16 {
                r[16] = 0x55u8.wrapping_sub(sum(&r[..16]));
            }
            assert_eq!(read(&r), None);
        }
    }
}
