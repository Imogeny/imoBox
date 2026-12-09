use std::collections::HashMap;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use imobox_core::HotkeyBindings;
use tracing::warn;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    ToggleTun,
    ToggleSystemProxy,
    ToggleWindow,
    ImportClipboard,
    ReloadCore,
}

impl HotkeyAction {
    pub fn label_zh(&self) -> &'static str {
        match self {
            HotkeyAction::ToggleTun => "切换 TUN 模式",
            HotkeyAction::ToggleSystemProxy => "切换系统代理",
            HotkeyAction::ToggleWindow => "显示/隐藏主窗口",
            HotkeyAction::ImportClipboard => "从剪贴板导入",
            HotkeyAction::ReloadCore => "重载内核",
        }
    }
}

pub struct HotkeyController {
    manager: GlobalHotKeyManager,
    registered: Vec<HotKey>,
    id_to_action: HashMap<u32, HotkeyAction>,
}

impl HotkeyController {
    pub fn new() -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        Ok(Self {
            manager,
            registered: Vec::new(),
            id_to_action: HashMap::new(),
        })
    }

    /// Registers all configured hotkeys. Returns non-fatal warnings for any invalid or conflicting bindings.
    pub fn apply_bindings(&mut self, bindings: &HotkeyBindings) -> Vec<String> {
        // Unregister existing bindings cleanly
        self.unregister_all();

        let specs = [
            (HotkeyAction::ToggleTun, &bindings.toggle_tun),
            (HotkeyAction::ToggleSystemProxy, &bindings.toggle_system_proxy),
            (HotkeyAction::ToggleWindow, &bindings.toggle_window),
            (HotkeyAction::ImportClipboard, &bindings.import_clipboard),
            (HotkeyAction::ReloadCore, &bindings.reload_core),
        ];

        let mut warnings = Vec::new();
        for (action, combo) in specs {
            let trimmed = combo.trim();
            if trimmed.is_empty() {
                continue;
            }
            match parse_hotkey(trimmed) {
                Ok(hk) => match self.manager.register(hk) {
                    Ok(()) => {
                        self.id_to_action.insert(hk.id(), action);
                        self.registered.push(hk);
                    }
                    Err(e) => {
                        let msg = format!(
                            "热键 {} ({}) 注册失败（可能被其他程序或已运行实例占用）: {e}",
                            trimmed,
                            action.label_zh()
                        );
                        warn!("{msg}");
                        warnings.push(msg);
                    }
                },
                Err(e) => {
                    let msg = format!(
                        "热键格式无效 {} ({}): {e}",
                        trimmed,
                        action.label_zh()
                    );
                    warn!("{msg}");
                    warnings.push(msg);
                }
            }
        }
        warnings
    }

    pub fn unregister_all(&mut self) {
        if !self.registered.is_empty() {
            let _ = self.manager.unregister_all(&self.registered);
            self.registered.clear();
        }
        self.id_to_action.clear();
    }

    pub fn poll_actions(&self) -> Vec<HotkeyAction> {
        let mut actions = Vec::new();
        while let Ok(evt) = GlobalHotKeyEvent::receiver().try_recv() {
            if evt.state == HotKeyState::Pressed {
                if let Some(&act) = self.id_to_action.get(&evt.id) {
                    actions.push(act);
                }
            }
        }
        actions
    }

    pub fn lookup_action(&self, id: u32) -> Option<HotkeyAction> {
        self.id_to_action.get(&id).copied()
    }
}

pub fn parse_hotkey(combo: &str) -> Result<HotKey, String> {
    let mut mods = Modifiers::empty();
    let mut key_code: Option<Code> = None;

    for raw_part in combo.split('+') {
        let part = raw_part.trim().to_uppercase();
        if part.is_empty() {
            continue;
        }
        match part.as_str() {
            "CTRL" | "CONTROL" => mods |= Modifiers::CONTROL,
            "ALT" => mods |= Modifiers::ALT,
            "SHIFT" => mods |= Modifiers::SHIFT,
            "WIN" | "SUPER" | "META" | "CMD" => mods |= Modifiers::SUPER,
            other => {
                key_code = Some(parse_key_code(other)?);
            }
        }
    }

    let code = key_code.ok_or_else(|| "missing key code".to_string())?;
    let opt_mods = if mods.is_empty() { None } else { Some(mods) };
    Ok(HotKey::new(opt_mods, code))
}

fn parse_key_code(key: &str) -> Result<Code, String> {
    let code = match key {
        "A" => Code::KeyA,
        "B" => Code::KeyB,
        "C" => Code::KeyC,
        "D" => Code::KeyD,
        "E" => Code::KeyE,
        "F" => Code::KeyF,
        "G" => Code::KeyG,
        "H" => Code::KeyH,
        "I" => Code::KeyI,
        "J" => Code::KeyJ,
        "K" => Code::KeyK,
        "L" => Code::KeyL,
        "M" => Code::KeyM,
        "N" => Code::KeyN,
        "O" => Code::KeyO,
        "P" => Code::KeyP,
        "Q" => Code::KeyQ,
        "R" => Code::KeyR,
        "S" => Code::KeyS,
        "T" => Code::KeyT,
        "U" => Code::KeyU,
        "V" => Code::KeyV,
        "W" => Code::KeyW,
        "X" => Code::KeyX,
        "Y" => Code::KeyY,
        "Z" => Code::KeyZ,
        "0" => Code::Digit0,
        "1" => Code::Digit1,
        "2" => Code::Digit2,
        "3" => Code::Digit3,
        "4" => Code::Digit4,
        "5" => Code::Digit5,
        "6" => Code::Digit6,
        "7" => Code::Digit7,
        "8" => Code::Digit8,
        "9" => Code::Digit9,
        "F1" => Code::F1,
        "F2" => Code::F2,
        "F3" => Code::F3,
        "F4" => Code::F4,
        "F5" => Code::F5,
        "F6" => Code::F6,
        "F7" => Code::F7,
        "F8" => Code::F8,
        "F9" => Code::F9,
        "F10" => Code::F10,
        "F11" => Code::F11,
        "F12" => Code::F12,
        "SPACE" => Code::Space,
        "TAB" => Code::Tab,
        "ENTER" => Code::Enter,
        "ESC" | "ESCAPE" => Code::Escape,
        _ => return Err(format!("unsupported key: {key}")),
    };
    Ok(code)
}
