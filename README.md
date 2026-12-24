# imoBox

轻量、秒开、低占用的跨平台代理客户端（**Windows x64 + Android 15–17 arm64**），Rust 核心共享编排官方原版 **sing-box** 与 **Xray** 双核（零魔改内核，随时可自由替换升级）。

## 核心特性

- **双核无感融合（默认 sing-box，分组可切 Xray）**
  - 按分组配置默认内核，也支持单节点覆盖，且自动识别协议专属内核（如 Hysteria2 / TUIC 自动走 `sing-box`，XHTTP 自动走 `Xray`）。
  - 开启代理或 TUN/VPN 运行期间自动锁定内核与路径修改，避免运行中误切导致状态不一致。
- **NekoBox 风格链式代理（同核原生 + 跨核自动搭桥）**
  - 链式代理作为独立条目，按顺序配置 `[前置节点 -> ... -> 落地节点]`。
  - 同核链直接编译为 `detour`（sing-box）或 `sockopt.dialerProxy`（Xray）单进程串联；跨核链自动分配本地回环桥接端口无感串联。
- **AI Agent 代理优化（Gemini & Antigravity）**
  - 内置并支持自定义规则 [rules/ai-agent-gemini-antigravity.json](rules/ai-agent-gemini-antigravity.json)，自动锁定 Gemini / AI Studio / Antigravity（含 Google Code Assist 后端）走代理与远程 DNS，拦截其 QUIC（UDP/443）稳定 TCP/H2/gRPC 长连接并启用 TCP Keep-Alive。
- **双核统一 TUN / Android VPN 体验**
  - **Windows**：`sing-box` 单进程原生 TUN；`Xray` 开启 TUN 时自动由轻量 `sing-box` 接管 TUN 网卡并放行 `xray.exe` 避免路由回环；系统代理 / TUN 开关与内核启停自动联动（任一开启即启动内核，全部关闭自动卸载），支持可拉伸实时日志面板。
  - **Android 15–17（arm64-v8a）**：独立 `:vpn` 后台进程（`foregroundServiceType="specialUse"`，规避 Android 15 `dataSync` 6 小时强杀限制）+ 全量 **16 KB 内存页对齐** + 纯 C `hev-socks5-tunnel` 接管 `VpnService` TUN FD + 原生 `protect_path` Socket 保护通道，单核模式下仅拉起 1 个原版 Go 内核进程，省内存零回环；配备 NekoBox 风格居中圆形小鱼渐变启停按钮、分应用代理、下拉快捷磁贴（`TileService`）与平板/折叠屏自适应布局。
  - 针对 XTLS Vision 节点自动在本地 0ms 拦截 QUIC（UDP/443），避免无效上游握手与日志刷屏。
- **DNS 首选 IP DoH 预设**
  - 内置免 bootstrap 域名依赖的远程 DoH 预设（Cloudflare `1.1.1.1`/`1.0.0.1`、Google `8.8.8.8`/`8.8.4.4`、Quad9 `9.9.9.9`）与直连 DNS 预设（阿里/腾讯），同时支持自由定制。
- **统一「节点配置」入口 & 跨端配置互通**
  - 支持从剪贴板导入、URL 订阅导入（含流量信息解析）、手动可视化新建/编辑常用协议节点（VLESS / VMess / Trojan / Shadowsocks / Hysteria2 / TUIC / SOCKS5 / HTTP）及链式代理。
  - Windows 与 Android 共用同一套 `imobox-core` 数据结构，可直接导入/导出 `state.json` 互通。
- **极致轻量化优化**
  - Windows：单文件 Rust GUI（`egui / eframe`，约 5 MB），零拷贝只读内存映射系统字体，隐藏托盘自动裁剪工作集，事件驱动 Win32 托盘（空载 0% CPU）。
  - Android：原生 Kotlin + Jetpack Compose (Material 3) + Rust `libimobox_ffi.so`，Go 双核 `GOGC`/`GOMEMLIMIT` 软上限控制。

## 快速开始

### Windows x64
1. 前往 [Releases](../../releases) 下载最新的 `imoBox-v0.2.3-win64.zip` 并解压到任意英文路径。
2. 压缩包内已附带从官方源码编译的 `bin/sing-box.exe`（v1.14.5）与 `bin/xray.exe`（v26.11.9），双击 `imobox.exe` 即可直接运行（便携模式，配置保存在同目录 `data/state.json`）。
3. 如需开启 **TUN 模式**，可在「设置 → TUN 模式」点击「以管理员身份重启」，即可通过热键或托盘无弹窗秒切 TUN。

### macOS（Apple Silicon M1–M4+ & Intel 白苹果，macOS 13+）
1. 前往 [Releases](../../releases) 下载对应架构的 `.dmg`：
   - Apple Silicon（M1/M2/M3/M4）：`imoBox-v0.2.3-macos-arm64.dmg`
   - Intel Mac：`imoBox-v0.2.3-macos-x64.dmg`
2. 打开 `.dmg` 将 `imoBox.app` 拖入 `Applications` 文件夹（已内置官方原版 `sing-box` 与 `Xray` 并完成 Ad-Hoc 签名，**无需关闭 SIP**，数据保存在 `~/Library/Application Support/imoBox/`）。
3. 开源免费版未购买 Apple 公证证书，macOS 15 Sequoia+ 白苹果首次运行如遇 Gatekeeper 提示，任选以下一种方式放行即可：
   - **终端一键放行（推荐）**：`xattr -cr /Applications/imoBox.app`
   - **图形界面放行**：尝试打开后前往「系统设置 → 隐私与安全性」，底部点击 **仍要打开**。
4. 系统代理免密码开箱即用；如需开启 **TUN (`utun`) 模式**，在「设置 → TUN 模式」点击「以管理员身份重启」并通过 Touch ID / 密码授权即可。

### Android 15–17（arm64-v8a，兼容 Android 10+）
1. 前往 [Releases](../../releases) 下载最新的 `imoBox-v0.2.3-android-arm64.apk` 并直接安装。
2. APK 内已封装 16 KB 内存页对齐的官方 `sing-box`（v1.14.5）、`Xray-core`（v26.11.9）、`hev-socks5-tunnel`、Rust 共享引擎 `libimobox_ffi.so` 及内置精简大陆分流规则（`geoip`/`geosite`）。
3. 首次点击连接时授权系统 VPN 权限，即可在通知栏或下拉快捷开关（Tile）一键启停。

## 目录结构

```text
├── crates/
│   ├── imobox-core/      # 统一节点 IR、分组、链式模型与原子持久化（桌面 & Android 共享）
│   ├── imobox-parser/    # URL 订阅拉取与多格式剪贴板/文本解析（桌面 & Android 共享）
│   ├── imobox-config/    # sing-box (1.14+) / Xray (26+) JSON 编译器（含 Windows TUN 与 Android 模式）
│   ├── imobox-ffi/       # Android JNI 桥接层（编译为 16KB 对齐 libimobox_ffi.so）
│   ├── imobox-engine/    # 桌面端内核进程守护（Win32 Job Object）、TCPing 测速与日志缓冲
│   ├── imobox-platform/  # Windows 系统代理、原生三态托盘、全局热键、提权与内存裁剪
│   └── imobox-app/       # egui (eframe) 桌面主程序与后台调度 Actor
├── android/              # Kotlin + Jetpack Compose (Material 3) Android 客户端与 :vpn 服务
├── docs/DESIGN.md        # 架构设计文档
└── bin/                  # 外置官方 sing-box.exe 与 xray.exe（不入库）
```

## 从源码构建

```powershell
# 1. 运行 Rust 单元测试（含实核配置校验与 FFI 测试）
cargo test --workspace

# 2. 编译 Windows 发布版
cargo build --release -p imobox-app

# 3. 编译 Android 原生 FFI (需配置 NDK r28+ 16KB 对齐)
cargo build --release --target aarch64-linux-android -p imobox-ffi
```

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
