# imoBox 架构设计文档（sing-box + Xray 轻量双核桌面客户端）

> 项目代号：**imoBox**  
> 目标：打造一款**启动快、界面简洁、常驻内存低、零魔改内核**的 Rust 桌面代理客户端（`egui / eframe`）。  
> 第一阶段聚焦 **Windows x64**，并通过极薄的平台抽象层（Trait）为后续 **Linux** 扩展预留无痛接口。

---

## 1. 核心设计原则与已确认决策

1. **零魔改内核，外置原版二进制**：
   - 仅调度上游官方原版 `sing-box` 与 `xray` 可执行文件，上游更新直接替换二进制即可。
2. **托盘 + 热键优先的高效交互**：
   - 复刻老版 v2rayN / NekoBox 的干练直觉：90% 日常操作（切节点、切系统代理、切 TUN、切路由、剪贴板导入）通过**原生托盘右键菜单 + 全局热键**毫秒完成，主窗口关闭后退居托盘低开销常驻。
3. **GUI 路线（已选 A）**：
   - 纯 Rust 跨平台轻量 GUI（无 Electron / 无 WebView），界面层极薄，与核心业务解耦。
4. **链式代理交互（已选 A — NekoBox 风格）**：
   - 链式代理作为独立条目（`ChainProfile`）存在，用户按顺序选择 `[前置节点 -> ... -> 落地节点]`（支持多跳），创建后在节点列表中像普通节点一样选中、测速与切换。
5. **分组内核策略**：
   - 每个分组可独立指定内核（默认 `sing-box`，可切换为 `xray`），并保留节点级可选覆盖能力。

---

## 2. 分层架构与 Cargo Workspace 规划

核心业务全部沉淀为无 UI 依赖的纯 Rust 库，确保将来更换 GUI、移植 Linux 或增加 CLI 控制端时零重写：

```text
imoBox/
├── Cargo.toml                  # Cargo Workspace 根配置
├── docs/
│   └── DESIGN.md               # 本文档
├── bin/                        # 外置官方内核目录（不提交二进制到 git）
│   ├── sing-box.exe
│   └── xray.exe
└── crates/
    ├── imobox-core/            # 节点统一 IR、分组、链式条目、全局设置、原子 JSON 持久化
    ├── imobox-parser/          # URL 订阅拉取 + 剪贴板多格式解析（URI / Base64 / Clash YAML / Raw JSON）
    ├── imobox-config/          # IR -> sing-box (1.12–1.14+ typed DNS & rule actions) / Xray JSON 编译、链式与 TUN 桥接
    ├── imobox-engine/          # 内核进程守护（Win32 Job Object）、端口分配、并发 TCPing 测速、日志缓冲
    ├── imobox-platform/        # 系统代理、原生 Win32 托盘菜单、全局热键、管理员提权
    └── imobox-app/             # egui (eframe) 极薄视图层 + 独立托盘/热键消息线程 + Tokio 后台 Actor
```

---

## 3. 核心数据模型（`core-model`）

### 3.1 统一节点中间表示（Node IR）
所有导入来源（订阅 / 剪贴板 / 手动编辑）统一归一化为内核无关的 `Profile` 结构，支持两类条目：
- `ProfileKind::Node(NodeConfig)`：单跳代理节点
- `ProfileKind::Chain(ChainConfig)`：NekoBox 风格多跳链式条目

```rust
pub enum CoreType {
    SingBox, // 默认
    Xray,
}

pub enum RoutingMode {
    BypassCn, // 绕过大陆与局域网
    Global,   // 全局代理
    Direct,   // 全局直连
}

pub struct Group {
    pub id: Uuid,
    pub name: String,
    pub core: CoreType,                 // 分组默认内核（默认 SingBox）
    pub subscription_url: Option<String>,
    pub user_agent: Option<String>,
    pub last_updated: Option<DateTime<Utc>>,
}

pub struct ChainConfig {
    /// 流量转发顺序：hops[0]（前置入口）-> ... -> hops[last]（最终落地，目标网站看到其 IP）
    pub hops: Vec<Uuid>,
}
```

### 3.2 首批支持的协议与传输层（`NodeConfig`）
| 协议 | 关键字段 | sing-box | Xray |
| --- | --- | :---: | :---: |
| `VLESS` | UUID, flow (`xtls-rprx-vision`), encryption | 支持 | 支持 |
| `VMess` | UUID, alterId, security | 支持 | 支持 |
| `Trojan` | password | 支持 | 支持 |
| `Shadowsocks` | method (AEAD / 2022), password, plugin | 支持 | 支持 |
| `Hysteria2` | password, obfs, up/down mbps, ports | 支持 | 不支持（自动提示/切核） |
| `TUIC` | UUID, password, congestion_control, udp_relay_mode | 支持 | 不支持 |
| `SOCKS5` / `HTTP` | username, password | 支持 | 支持 |
| `RawOutbound` | 原始 sing-box / Xray outbound JSON 透传 | 透传 | 透传 |

- **传输层（Transport）**：`tcp`、`ws`、`grpc`、`httpupgrade`、`xhttp`（Xray 专属，检测到 `xhttp` 时可自动提醒或按需走 Xray）。
- **TLS 安全层**：`none`、`tls`（SNI / ALPN / uTLS fingerprint / allowInsecure）、`reality`（publicKey / shortId / spiderX）。

---

## 4. 订阅与剪贴板解析（`sub-parser`）

统一入口 `parse_import_text(raw: &str) -> ParseResult`，按顺序自动识别：
1. **单条/多行原始 JSON**：检测是否为完整 sing-box outbound 或 Xray outbound 片段。
2. **Clash / Mihomo YAML**：检测含 `proxies:` 顶层键时，仅解析节点列表（不强耦合复杂规则引擎），大幅提升机场订阅兼容性。
3. **Base64 解码回退**：尝试标准 / URL-safe / 无填充 Base64 解码为多行 URI。
4. **逐行 URI 解析**：支持 `vless://`、`vmess://`、`trojan://`、`ss://`、`hysteria2://` / `hy2://`、`tuic://`、`socks://` / `socks5://`、`http://` / `https://`。
5. **URL 订阅拉取**：支持可选经由当前代理或直连拉取，读取 `Subscription-Userinfo` 响应头展示流量与到期时间，按节点去重/保留选中状态更新分组。

---

## 5. 双核编排、链式代理与 TUN 融合（`config-gen` + `engine-mgr`）

### 5.1 常规单节点运行矩阵
| 目标内核 | 非 TUN（系统代理 / 本地 Mixed 端口） | TUN 模式 |
| --- | --- | --- |
| **sing-box** | 单进程 `sing-box`（`mixed` 入站 + 分流 + 出站） | 单进程 `sing-box`（`tun` + `mixed` 入站 + 分流 + 出站），内存最低 |
| **Xray** | 单进程 `xray`（`socks`+`http` 入站 + 分流 + 出站） | **双核无感桥接**：极简 `sing-box` 接管 Windows TUN 网卡，流量经本地回环 SOCKS5 转发给 `xray`；无需第三方 `tun2socks` |

### 5.2 Windows TUN 防回环机制（关键避坑）
当 `sing-box` 作为 TUN 网关而下游还有另一个内核进程（如 `xray.exe` 或跨核前置 `sing-box.exe`）时：
- `sing-box` 配置 `route.auto_detect_interface: true`，直连流量直接绑定物理网卡。
- 在 `sing-box` 的 `route.rules` 最高优先级添加：
  - `process_path` 匹配下游内核可执行文件路径（精确放行下游内核发往远程节点的加密流量 -> `direct`）。
  - 回环与私有网段保护（`127.0.0.0/8`、`::1/128` 排除出 TUN）。
- 保证下游内核的出站连接绝不会被 TUN 网卡重新捕获导致死循环。

### 5.3 NekoBox 风格链式代理编译算法（同核原生 + 跨核自动搭桥）
假设链式条目为 `[H1 (前置), H2, ..., Hn (落地)]`，每个节点按其所属分组解析出目标内核 `core(Hi)`：
1. **循环依赖检测**：禁止链式条目嵌套引用自身或形成环；编译前展开并校验所有跳数有效。
2. **连续同核合并（Segment 切分）**：
   - 若所有跳都在 `sing-box`：单进程 `sing-box`，令 `H_i.detour = tag(H_{i-1})`（`i >= 2`），路由最终指向 `tag(H_n)`。
   - 若所有跳都在 `Xray`：单进程 `xray`，令 `H_i.streamSettings.sockopt.dialerProxy = tag(H_{i-1})`（`i >= 2`），路由最终指向 `tag(H_n)`。
3. **跨核桥接（存在多个 Segment：`S_1, S_2, ..., S_k`）**：
   - 按顺序从最前置段 `S_1` 启动到最终落地段 `S_k`：
     - 每一前置段 `S_j` 仅暴露一个本地随机端口 `127.0.0.1:<port_j>` 的 SOCKS5 入站，且不加载复杂路由规则（极低内存），直接转发至本段末跳。
     - 下一段 `S_{j+1}` 自动注入一个合成 `socks` 出站 `bridge_prev -> 127.0.0.1:<port_j>`，并让本段首跳通过 `detour` 或 `dialerProxy` 指向 `bridge_prev`。
   - 启动时等待前一段端口就绪（TCP probe，毫秒级）再拉起下一段；切换/退出时逆序优雅关闭。

### 5.4 进程安全托管（防僵尸内核）
- Windows 下使用 **Win32 Job Object**（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）托管所有启动的 `sing-box.exe` / `xray.exe` 子进程。
- 即使主程序异常崩溃或被任务管理器强杀，操作系统内核会自动清理所有子内核进程，绝不残留僵尸进程或占用端口。

---

## 6. Windows 平台能力（`platform` + `tun-service`）

1. **系统代理管理**：
   - 修改 `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`（`ProxyEnable`、`ProxyServer`、`ProxyOverride`），并调用 `InternetSetOptionW(INTERNET_OPTION_SETTINGS_CHANGED / REFRESH)` 立即生效。
   - **脏状态恢复**：开启系统代理时写入状态标记；正常退出自动清理；若上次异常崩溃，下次启动或退出时可自动恢复清理。
2. **原生 Win32 托盘菜单（`tray-icon` + `muda`）**：
   - 不依赖主窗口即可毫秒弹出，结构复刻老 v2rayN 直觉：
     - 当前节点状态头（只读展示：`[sing-box] 节点名`）
     - 系统代理开关（勾选）
     - **TUN 模式开关**（勾选）
     - 路由模式子菜单（绕过大陆 / 全局 / 直连）
     - **节点选择**（按分组二级菜单展开；单组节点 > 40 时自动分页/折叠防爆屏）
     - 从剪贴板导入 / 更新当前分组订阅
     - 显示主窗口 / 退出
   - 托盘图标按运行状态切换配色/徽标：**灰（未启动/直连） / 蓝（系统代理） / 紫或绿（TUN 开启）**，盲按热键后扫一眼右下角即确认生效。
3. **全局热键（Win32 `RegisterHotKey`）**：
   - 不使用全局键盘钩子，低开销且避免杀软误报。
   - 首批内置可自定义热键：
     - 切换 **TUN 模式**（如 `Ctrl+Alt+T`）
     - 切换 **系统代理**（如 `Ctrl+Alt+P`）
     - 显示 / 隐藏主窗口（如 `Ctrl+Alt+V`）
     - 从剪贴板导入（如 `Ctrl+Alt+I`）
     - 重载当前内核（如 `Ctrl+Alt+R`）
4. **TUN 热键免 UAC 弹窗**：
   - 方案一（便携/MVP 快速验证）：管理员权限启动主程序，热键直接无弹窗启停 TUN。
   - 方案二（日常推荐体验）：安装极轻量 Rust **Windows Service（`tun-service`）**，仅首次安装点一次 UAC；之后普通权限主程序通过带 ACL 校验的本地 Named Pipe（`\\.\pipe\<app>-tun-svc`）指令服务启停 TUN 内核，实现**按热键零弹窗毫秒切换**。

---

## 7. 界面信息架构（极简工具风）

主窗口保持 NekoBox / 老 v2rayN 的单页高效布局，拒绝多余层级与花哨动画：
- **顶部紧凑工具栏**：分组下拉选择 & 分组内核徽标（可快捷切换 `sing-box`/`Xray`）、`+ 剪贴板导入`、`更新订阅`、`+ 新建链式代理`、`测速`、搜索过滤框。
- **核心节点表格**：状态标记、备注名、协议（或 `CHAIN (N跳)`）、地址/端口、所属内核、延迟（绿/黄/红着色）。双击即切换激活，右键弹出编辑/复制链接/测试延迟/删除。
- **底部状态栏**：运行状态灯、本地端口（SOCKS/HTTP）、系统代理开关、TUN 开关、路由模式下拉、折叠式实时日志抽屉按钮。
- **链式代理编辑弹窗（NekoBox 风格）**：
  - 链名称 + 已选跳数顺序列表（支持上移/下移/删除，直观标出每跳使用的内核及是否触发跨核桥接） + 节点选择器（按分组过滤添加）。

---

## 8. 分阶段 MVP 开发路线图

- **Phase 1：纯 Rust 核心底座（无 UI，全单元测试覆盖）**
  - 初始化 Cargo Workspace，完成 `core-model`、`sub-parser`（URI / Base64 / Clash YAML / Raw JSON）、`config-gen`（sing-box 1.11+ 与 Xray JSON 生成，含同核/跨核链式编译与 TUN 桥接配置）。
- **Phase 2：双核调度与 Windows 平台集成**
  - 完成 `engine-mgr`（进程托管 + Job Object + 端口分配 + TCPing/URLTest 并发测速 + 日志流）与 `platform/windows`（注册表系统代理、原生托盘节点切换菜单、Win32 全局热键）。
- **Phase 3：极简主界面与链式编辑器**
  - 完成主表格、分组与内核切换、订阅管理、剪贴板导入、NekoBox 风格链式代理编辑器、托盘最小化常驻。
- **Phase 4：免 UAC 的 Windows TUN 后台服务与打磨**
  - 完成 `tun-service`（Windows Service + Named Pipe + 权限校验）、热键设置页、路由规则集（`.srs`/geo）自动下载与单目录绿色打包。
