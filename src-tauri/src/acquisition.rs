//! One reader may receive both unsolicited reports and replies.
use crate::core::state::DeviceUpdate;
pub const STREAM_BUFFER_SIZE: usize = 256;
pub type Parser = fn(&[u8]) -> Option<DeviceUpdate>;

pub type Exchange<'a> = dyn FnMut(&[u8], &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>> + 'a;
#[derive(Clone, Copy)]
pub struct Query {
    pub run: fn(&mut Exchange<'_>) -> Option<DeviceUpdate>,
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
        mut write: impl FnMut(&[u8]) -> Option<usize>,
        mut read: impl FnMut(&mut [u8], i32) -> Option<usize>,
        mut stream: impl FnMut(DeviceUpdate) -> bool,
    ) -> Option<DeviceUpdate> {
        let q = self.query?;
        (q.run)(&mut |request, accept| {
            if write(request)? != request.len() {
                return None;
            }
            let mut buf = vec![
                0;
                q.buffer_size.max(if self.stream.is_some() {
                    STREAM_BUFFER_SIZE
                } else {
                    0
                })
            ];
            for _ in 0..q.max_reads {
                let n = read(&mut buf, q.timeout_ms)?;
                if n == 0 {
                    break;
                }
                let packet = buf.get(..n)?;
                if accept(packet) {
                    return Some(packet.to_vec());
                }
                if let Some(update) = self.stream.and_then(|parse| parse(packet)) {
                    if !stream(update) {
                        break;
                    }
                }
            }
            None
        })
    }
}
