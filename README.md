# imoBox

轻量、秒开、低占用的 Rust 桌面代理客户端，原生编排官方原版 **sing-box** 与 **Xray** 双核（零魔改内核，随时可自由替换升级）。

## 核心特性

- **双核无感融合（默认 sing-box，分组可切 Xray）**
  - 按分组配置默认内核，也支持单节点覆盖，且自动识别协议专属内核（如 Hysteria2 / TUIC 自动走 `sing-box`，XHTTP 自动走 `Xray`）。
  - 开启代理或 TUN 运行期间自动锁定内核与路径修改，避免运行中误切导致状态不一致。
- **NekoBox 风格链式代理（同核原生 + 跨核自动搭桥）**
  - 链式代理作为独立条目，按顺序配置 `[前置节点 -> ... -> 落地节点]`。
  - 同核链直接编译为 `detour`（sing-box）或 `sockopt.dialerProxy`（Xray）单进程串联；跨核链自动分配本地回环桥接端口无感串联。
- **双核统一 TUN 体验**
  - `sing-box` 单进程原生 TUN；`Xray` 开启 TUN 时自动由轻量 `sing-box` 接管 TUN 网卡并放行 `xray.exe` 避免路由回环，无需第三方 `tun2socks`。
  - 针对 XTLS Vision 节点自动在本地 0ms 拦截 QUIC（UDP/443），避免无效上游握手与日志刷屏。
- **任务栏托盘直选节点 + 可自定义全局热键（含 TUN 热键）**
  - 原生事件驱动 Win32 托盘线程（空载 0% CPU）：**左键双击**唤起主窗口，**右键**展开节点选择、系统代理、TUN 模式、路由切换与订阅操作菜单。
  - 托盘图标随模式实时变色（灰：未启动 / 蓝：系统代理 / 绿：TUN 开启）。
  - 全局热键默认留空防止与其他软件冲突，可在「设置 → 全局热键」中按需自定义。
- **统一「节点配置」入口**
  - 支持从剪贴板导入、URL 订阅导入（含流量信息解析）、手动可视化新建/编辑常用协议节点（VLESS / VMess / Trojan / Shadowsocks / Hysteria2 / TUIC / SOCKS5 / HTTP）及链式代理。
  - 导入自动识别 Base64 订阅、明文多行 URI、Clash/Mihomo YAML `proxies:` 节点段、单条 sing-box / Xray outbound JSON。
- **极致轻量化优化**
  - 单文件 Rust GUI（`egui / eframe`，约 5 MB），零拷贝只读内存映射系统字体，隐藏托盘自动裁剪工作集，Go 双核 `GOGC`/`GOMEMLIMIT` 内存软上限控制，Win32 Job Object 防止僵尸子进程。

## 快速开始（Windows x64）

1. 前往 [Releases](../../releases) 下载最新的 `imoBox-v0.1.1-win64.zip` 并解压到任意英文路径。
2. 压缩包内已附带从官方源码编译的 `bin/sing-box.exe`（v1.14.5）与 `bin/xray.exe`（v26.11.9），双击 `imobox.exe` 即可直接运行（便携模式，配置保存在同目录 `data/state.json`）。
3. 如需开启 **TUN 模式**，可在「设置 → TUN 模式」点击「以管理员身份重启」，即可通过热键或托盘无弹窗秒切 TUN。

## 目录结构

```text
├── crates/
│   ├── imobox-core/      # 统一节点 IR、分组、链式模型与原子持久化
│   ├── imobox-parser/    # URL 订阅拉取与多格式剪贴板/文本解析
│   ├── imobox-config/    # sing-box (1.14+) / Xray (26+) JSON 编译器（含链式与 TUN 桥接）
│   ├── imobox-engine/    # 内核进程守护（Win32 Job Object）、TCPing 测速与日志缓冲
│   ├── imobox-platform/  # 系统代理、原生托盘菜单、全局热键、管理员提权与内存裁剪
│   └── imobox-app/       # egui (eframe) 桌面主程序、事件驱动托盘线程与后台调度 Actor
├── docs/DESIGN.md        # 架构设计文档
└── bin/                  # 外置官方 sing-box.exe 与 xray.exe（不入库）
```

## 从源码构建

```powershell
# 运行全部单元测试（含实核配置校验）
cargo test --workspace

# 编译发布版
cargo build --release -p imobox-app
```

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
