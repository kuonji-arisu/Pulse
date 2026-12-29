//! One reader may receive both unsolicited reports and replies.
use crate::core::state::DeviceUpdate;
pub type Parser = fn(&[u8]) -> Option<DeviceUpdate>;

#[derive(Clone, Copy)]
pub struct Query {
    pub request: &'static [u8],
    pub parse: Parser,
    pub buffer_size: usize,
    pub timeout_ms: i32,
    pub max_reads: usize,
}
#[derive(Clone, Copy, Default)]
pub struct Policy {
    pub on_connect: bool,
    pub on_refresh: bool,
    pub interval: Option<u64>,
}
#[derive(Clone, Copy)]
pub struct Acquisition {
    pub stream: Option<Parser>,
    pub query: Option<Query>,
    pub policy: Policy,
}
impl Acquisition {
    pub const fn listen(parse: Parser) -> Self {
        Self {
            stream: Some(parse),
            query: None,
            policy: Policy {
                on_connect: false,
                on_refresh: false,
                interval: None,
            },
        }
    }
    pub fn exchange(
        &self,
        write: impl FnOnce(&[u8]) -> Option<usize>,
        mut read: impl FnMut(&mut [u8], i32) -> Option<usize>,
        mut stream: impl FnMut(DeviceUpdate) -> bool,
    ) -> Option<DeviceUpdate> {
        let q = self.query?;
        if write(q.request)? != q.request.len() {
            return None;
        }
        let mut buf = vec![0; q.buffer_size];
        for _ in 0..q.max_reads {
            let n = read(&mut buf, q.timeout_ms)?;
            if n == 0 {
                break;
            }
            let packet = buf.get(..n)?;
            if let Some(reply) = (q.parse)(packet) {
                return Some(reply);
            }
            if let Some(update) = self.stream.and_then(|parse| parse(packet)) {
                if !stream(update) {
                    break;
                }
            }
        }
        None
    }
}
