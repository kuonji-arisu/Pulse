//! Pair Windows collections only within the current interface's hardware container.
use crate::command::CommandError;
use hidapi::{DeviceInfo, HidApi, HidDevice};

pub struct Reports {
    output: HidDevice,
    feature: HidDevice,
}
impl Reports {
    pub fn open(
        api: &HidApi,
        info: &DeviceInfo,
        output: u16,
        feature: u16,
    ) -> Result<Self, CommandError> {
        let container = |dev: &hidapi::HidDevice| {
            dev.get_container_id()
                .ok()
                .map(|g| (g.data1, g.data2, g.data3, g.data4))
        };
        let device = info.open_device(api).map_err(|_| CommandError::Io)?;
        let id = container(&device)
            .filter(|id| *id != Default::default())
            .ok_or(CommandError::Io)?;
        let open = |usage| {
            let mut matches = api
                .device_list()
                .filter(|d| {
                    d.vendor_id() == info.vendor_id()
                        && d.product_id() == info.product_id()
                        && d.usage_page() == info.usage_page()
                        && d.usage() == usage
                })
                .filter_map(|d| d.open_device(api).ok())
                .filter(|d| container(d) == Some(id));
            let dev = matches.next().ok_or(CommandError::Io)?;
            if matches.next().is_some() {
                return Err(CommandError::Io);
            }
            Ok(dev)
        };

        Ok(Self {
            output: open(output)?,
            feature: open(feature)?,
        })
    }
    pub fn send(&self, packet: &[u8], expected: usize) -> Result<(), CommandError> {
        match self.output.write(packet) {
            Ok(n) if n == expected => Ok(()),
            _ => Err(CommandError::Io),
        }
    }
    pub fn feature<const N: usize>(&self, id: u8) -> Result<[u8; N], CommandError> {
        let mut b = [0; N];
        b[0] = id;
        match self.feature.get_feature_report(&mut b) {
            Ok(n) if n == N => Ok(b),
            _ => Err(CommandError::Io),
        }
    }
}
