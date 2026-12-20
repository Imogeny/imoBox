pub mod job;
pub mod log_buf;
pub mod tester;

use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use imobox_config::{compile_plan, ConfigError, ExecutionPlan, ProcessRole, ProcessSpec};
use imobox_core::{AppPaths, AppState, CoreType};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::time::sleep;
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::job::ProcessJob;
use crate::log_buf::{LogBuffer, LogLevel};

pub use log_buf::LogEntry;
pub use tester::tcping_profiles;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error(transparent)]
    Config(#[from] ConfigError),

    #[error("missing {core} executable at {path} (please place it in bin/ or configure the path in Settings)")]
    BinaryMissing { core: &'static str, path: String },

    #[error("failed to write runtime config {path}: {source}")]
    WriteConfig {
        path: String,
        source: std::io::Error,
    },

    #[error("failed to spawn {id}: {source}")]
    SpawnFailed { id: String, source: std::io::Error },

    #[error("core process {id} exited prematurely: {detail}")]
    EarlyExit { id: String, detail: String },

    #[error("timed out waiting for {id} on loopback port {port}")]
    ReadyTimeout { id: String, port: u16 },
}

#[derive(Debug, Clone)]
pub struct RunningSnapshot {
    pub profile_id: Uuid,
    pub profile_name: String,
    pub primary_core: CoreType,
    pub socks_port: u16,
    pub http_port: u16,
    pub uses_tun: bool,
    pub is_cross_core: bool,
    pub hop_summary: Vec<(String, CoreType)>,
    pub process_count: usize,
}

#[derive(Debug, Clone)]
pub enum EngineStatus {
    Stopped,
    Running(RunningSnapshot),
}

struct ManagedChild {
    id: String,
    child: Child,
}

pub struct EngineManager {
    paths: AppPaths,
    logs: LogBuffer,
    job: Option<ProcessJob>,
    children: Vec<ManagedChild>,
    status: EngineStatus,
}

impl EngineManager {
    pub fn new(paths: AppPaths, logs: LogBuffer) -> Self {
        Self {
            paths,
            logs,
            job: ProcessJob::new(),
            children: Vec::new(),
            status: EngineStatus::Stopped,
        }
    }

    pub fn status(&self) -> EngineStatus {
        self.status.clone()
    }

    pub fn logs(&self) -> LogBuffer {
        self.logs.clone()
    }

    pub async fn start(
        &mut self,
        state: &AppState,
        profile_id: Uuid,
    ) -> Result<RunningSnapshot, EngineError> {
        // Stop any existing core pipeline first
        self.stop().await;

        let profile_name = state
            .get_profile(profile_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Unknown".to_string());

        let rule_set_dir = self.paths.root_dir.join(&state.settings.rule_set_dir);
        let xray_bin = self.resolve_core_binary(state, CoreType::Xray);
        let xray_asset_dir = xray_bin.parent().map(Path::to_path_buf);

        let plan = compile_plan(
            state,
            profile_id,
            rule_set_dir.exists().then_some(rule_set_dir.as_path()),
            xray_asset_dir.as_deref(),
            allocate_ephemeral_port,
        )?;

        // Validate all required core binaries exist before spawning anything
        for spec in &plan.processes {
            let bin = self.resolve_core_binary(state, spec.core);
            if !bin.exists() {
                return Err(EngineError::BinaryMissing {
                    core: spec.core.display_name(),
                    path: bin.display().to_string(),
                });
            }
        }

        if let Err(e) = fs::create_dir_all(&self.paths.runtime_dir) {
            return Err(EngineError::WriteConfig {
                path: self.paths.runtime_dir.display().to_string(),
                source: e,
            });
        }

        self.logs.push(
            "engine",
            LogLevel::Info,
            format!(
                "启动节点「{}」| 主核: {} | 进程数: {} | TUN: {}",
                profile_name,
                plan.primary_core.display_name(),
                plan.processes.len(),
                if plan.uses_tun { "开" } else { "关" }
            ),
        );

        // Launch processes sequentially so bridge segments are listening before downstream cores start
        for spec in &plan.processes {
            match self.spawn_process(state, spec).await {
                Ok(managed) => {
                    self.children.push(managed);
                }
                Err(e) => {
                    error!("failed launching {}: {e}", spec.id);
                    self.logs
                        .push("engine", LogLevel::Error, format!("启动失败: {e}"));
                    self.stop().await;
                    return Err(e);
                }
            }
        }

        let snapshot = RunningSnapshot {
            profile_id,
            profile_name,
            primary_core: plan.primary_core,
            socks_port: plan.socks_port,
            http_port: plan.http_port,
            uses_tun: plan.uses_tun,
            is_cross_core: plan.is_cross_core,
            hop_summary: plan.hop_summary,
            process_count: plan.processes.len(),
        };
        self.status = EngineStatus::Running(snapshot.clone());
        Ok(snapshot)
    }

    pub async fn stop(&mut self) {
        if self.children.is_empty() {
            self.status = EngineStatus::Stopped;
            return;
        }
        info!("stopping {} core process(es)", self.children.len());
        // Stop in reverse order (user-facing gateway first, then bridge segments)
        while let Some(mut mc) = self.children.pop() {
            let _ = mc.child.kill().await;
            let _ = mc.child.wait().await;
            self.logs
                .push("engine", LogLevel::Info, format!("已停止进程 {}", mc.id));
        }
        self.status = EngineStatus::Stopped;
    }

    /// Checks whether any spawned core process has unexpectedly exited.
    pub fn poll_health(&mut self) -> Option<String> {
        for mc in &mut self.children {
            if let Ok(Some(exit_status)) = mc.child.try_wait() {
                let msg = format!("内核进程 {} 异常退出 ({exit_status})", mc.id);
                warn!("{msg}");
                self.logs.push("engine", LogLevel::Error, msg.clone());
                self.status = EngineStatus::Stopped;
                return Some(msg);
            }
        }
        None
    }

    /// Resolves `sing-box` / `xray`, checking configured path, `bin/`, and PATH.
    pub fn resolve_core_binary(&self, state: &AppState, core: CoreType) -> PathBuf {
        #[cfg(windows)]
        let (sb_exe, xr_exe) = ("sing-box.exe", "xray.exe");
        #[cfg(not(windows))]
        let (sb_exe, xr_exe) = ("sing-box", "xray");

        let (configured, exe_name) = match core {
            CoreType::SingBox => (&state.settings.singbox_path, sb_exe),
            CoreType::Xray => (&state.settings.xray_path, xr_exe),
        };

        let primary = self.paths.resolve_binary(configured, exe_name);
        if primary.exists() {
            return primary;
        }

        // Fallback: look for sing-box / xray in PATH
        if let Ok(path_var) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let candidate = dir.join(exe_name);
                if candidate.exists() {
                    return candidate;
                }
            }
        }

        primary
    }

    async fn spawn_process(
        &self,
        state: &AppState,
        spec: &ProcessSpec,
    ) -> Result<ManagedChild, EngineError> {
        let bin = self.resolve_core_binary(state, spec.core);
        let cfg_path = self.paths.runtime_dir.join(format!("{}.json", spec.id));
        let cfg_text = serde_json::to_string_pretty(&spec.config).unwrap_or_default();
        fs::write(&cfg_path, cfg_text).map_err(|source| EngineError::WriteConfig {
            path: cfg_path.display().to_string(),
            source,
        })?;

        let mut cmd = Command::new(&bin);
        match spec.core {
            CoreType::SingBox => {
                cmd.arg("run").arg("--disable-color").arg("-c").arg(&cfg_path);
            }
            CoreType::Xray => {
                cmd.arg("run").arg("-c").arg(&cfg_path);
                if let Some(asset_dir) = bin.parent() {
                    cmd.env("XRAY_LOCATION_ASSET", asset_dir);
                }
            }
        }

        // Tune Go GC & soft memory limit so sing-box / Xray aggressively return unused heap pages
        let mem_limit = match spec.role {
            ProcessRole::Primary => "28MiB",
            ProcessRole::BridgeSegment | ProcessRole::TunGateway => "16MiB",
        };
        cmd.env("GOGC", "40").env("GOMEMLIMIT", mem_limit);

        cmd.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|source| EngineError::SpawnFailed {
            id: spec.id.clone(),
            source,
        })?;

        if let (Some(job), Some(pid)) = (&self.job, child.id()) {
            job.assign_pid(pid);
        }

        // Attach async log capture tasks
        if let Some(stdout) = child.stdout.take() {
            let logs = self.logs.clone();
            let src = spec.id.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if !line.trim().is_empty() {
                        logs.push(&src, LogLevel::Core, line);
                    }
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let logs = self.logs.clone();
            let src = spec.id.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if !line.trim().is_empty() {
                        logs.push(&src, LogLevel::Core, line);
                    }
                }
            });
        }

        // Wait until loopback port is listening (or detect early crash)
        if let Some(port) = spec.wait_ready_port {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Ok(Some(status)) = child.try_wait() {
                    // Brief pause so stderr reader drains final error line
                    sleep(Duration::from_millis(80)).await;
                    let last_err = self
                        .logs
                        .tail(4)
                        .into_iter()
                        .map(|e| e.message)
                        .collect::<Vec<_>>()
                        .join(" | ");
                    return Err(EngineError::EarlyExit {
                        id: spec.id.clone(),
                        detail: format!("exit={status}; {last_err}"),
                    });
                }

                if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                    self.logs.push(
                        "engine",
                        LogLevel::Info,
                        format!("{} 就绪 (127.0.0.1:{})", spec.id, port),
                    );
                    break;
                }

                if Instant::now() >= deadline {
                    let _ = child.kill().await;
                    return Err(EngineError::ReadyTimeout {
                        id: spec.id.clone(),
                        port,
                    });
                }
                sleep(Duration::from_millis(60)).await;
            }
        }

        Ok(ManagedChild {
            id: spec.id.clone(),
            child,
        })
    }

    pub fn last_plan_preview(
        &self,
        state: &AppState,
        profile_id: Uuid,
    ) -> Result<ExecutionPlan, ConfigError> {
        let mut p = 41000u16;
        compile_plan(state, profile_id, None, None, || {
            let v = p;
            p += 1;
            Ok(v)
        })
    }
}

fn allocate_ephemeral_port() -> Result<u16, ConfigError> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| ConfigError::PortAllocation(e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| ConfigError::PortAllocation(e.to_string()))?
        .port();
    drop(listener);
    Ok(port)
}
