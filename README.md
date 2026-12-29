# Pulse

Pulse 是一个 Windows 11 托盘小工具。点一下托盘图标，就能在同一个面板里看到鼠标和键盘还剩多少电，无需安装各家的管理软件。

<img src="docs/assets/runtime.png" width="330" alt="Pulse 面板，显示雷柏 VT3S Pro V2 的电量和 DPI，以及迈从 G87 V2 的电量">

关掉面板后，Pulse 会留在托盘里继续监测。默认在电量降到 15% 时提醒一次，阈值可以在设置里改。要彻底退出，右键单击托盘图标，选择「退出 Pulse」。

## 支持的设备

| 型号 | 连接方式 | 可查看 |
| --- | --- | --- |
| 雷柏 VT3S Pro V2 | 2.4 GHz 接收器 | 电量、充电状态、当前 DPI |
| 迈从 G87 V2 | 2.4 GHz 接收器、USB 有线 | 电量、充电状态 |
| [ATK 烈空 F1 V2](docs/atk-f1-v2.md) | 2.4 GHz 接收器、USB 有线（均待实测） | 电量、充电状态 |

ATK 8K 接收器可搭配多款鼠标。读不到具体型号时，面板会显示「ATK 8K Mouse」。有线和无线同时接入可能显示两张卡片。

VT3S Pro V2 使用 2.4 GHz 接收器时，点鼠标卡片进入详情页，选择「读取档位」。你可以切换已有档位，或输入 DPI 值并点「应用」，将当前档位的两轴灵敏度设为同一数值。打开面板、刷新设备和后台监测都不会修改设置。

进入 G87 V2 详情页，切换「键盘灯光」即可一起开关当前板载配置的背光灯和指示灯。开启时恢复本次连接中各灯区在当前配置和灯效下的上次非零亮度，没有记录时使用 100%。只有一组灯亮时，点击会先全部关闭。灯光写入已在 2.4 GHz 接收器上验证，USB 有线尚未实测。

**鼠标一直显示「等待上报」？** 试着移动一下鼠标。VT3S Pro V2 会主动上报数据，点「刷新设备」也要等它发来下一条读数。G87 V2 则由 Pulse 定时查询，点刷新可以提前查一次。

## 从源码构建

需要 Node.js 22.12+、pnpm、Rust stable（MSVC）、Visual Studio C++ 生成工具和 Windows SDK。运行 Pulse 需要 WebView2。

在项目根目录打开 PowerShell，执行以下命令。

```powershell
pnpm install --frozen-lockfile
pnpm tauri build --no-bundle
.\src-tauri\target\release\pulse.exe
```

开发时运行 `pnpm tauri dev`。如果托盘里已有 Pulse，请先退出。

<details>
<summary>连接实物设备运行测试</summary>

接入上表中的设备，退出正在运行的 Pulse，再执行以下命令。测试 VT3S Pro V2 时，请在 15 秒内移动鼠标。

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --release hardware -- --ignored --nocapture
```

</details>

[MIT](LICENSE) · [开发指南](ARCHITECTURE.md) · [设备架构决策](docs/ADR-001.md) · [性能测试](docs/performance.md)

## 致谢

设备适配参考了 [Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) 中的[雷柏状态报文说明](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/main/docs/rapoo.md)和[迈从键盘查询实现](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/main/src/drivers/mchose_keyboard.cpp)。
