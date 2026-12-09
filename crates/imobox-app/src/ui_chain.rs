use egui::{RichText, Ui};
use imobox_core::{AppState, Profile, ProfileKind};
use uuid::Uuid;

use crate::backend::{build_chain_topology_hint, BackendCmd, BackendHandle};
use crate::theme::Palette;

#[derive(Debug, Clone)]
pub struct ChainEditorModal {
    pub editing_id: Option<Uuid>,
    pub target_group_id: Uuid,
    pub name: String,
    pub hops: Vec<Uuid>,
    pub picker_group_filter: Option<Uuid>,
    pub picker_search: String,
}

impl ChainEditorModal {
    pub fn new_for_group(group_id: Uuid) -> Self {
        Self {
            editing_id: None,
            target_group_id: group_id,
            name: "链式代理".to_string(),
            hops: Vec::new(),
            picker_group_filter: None,
            picker_search: String::new(),
        }
    }

    pub fn edit_existing(profile: &Profile) -> Option<Self> {
        let ProfileKind::Chain(chain) = &profile.kind else {
            return None;
        };
        Some(Self {
            editing_id: Some(profile.id),
            target_group_id: profile.group_id,
            name: profile.name.clone(),
            hops: chain.hops.clone(),
            picker_group_filter: None,
            picker_search: String::new(),
        })
    }
}

pub fn show_chain_editor(
    ctx: &egui::Context,
    modal: &mut ChainEditorModal,
    state: &AppState,
    backend: &BackendHandle,
) -> bool {
    let mut keep_open = true;
    let mut saved = false;

    let screen = ctx.screen_rect();
    let max_h = (screen.height() - 36.0).max(320.0);
    let default_h = max_h.min(500.0);

    egui::Window::new(if modal.editing_id.is_some() {
        "编辑链式代理"
    } else {
        "新建链式代理"
    })
    .collapsible(false)
    .resizable(true)
    .constrain(true)
    .pivot(egui::Align2::CENTER_CENTER)
    .default_pos(screen.center())
    .default_width(640.0)
    .default_height(default_h)
    .min_width(520.0)
    .min_height(320.0)
    .max_height(max_h)
    .open(&mut keep_open)
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("条目名称:");
            ui.add(egui::TextEdit::singleline(&mut modal.name).desired_width(250.0));
            ui.label("所属分组:");
            let grp_name = state
                .get_group(modal.target_group_id)
                .map(|g| g.name.as_str())
                .unwrap_or("默认分组");
            egui::ComboBox::from_id_salt("chain_target_group")
                .selected_text(grp_name)
                .show_ui(ui, |ui| {
                    for g in &state.groups {
                        ui.selectable_value(&mut modal.target_group_id, g.id, &g.name);
                    }
                });
        });

        ui.add_space(6.0);
        let (hint, is_cross) = build_chain_topology_hint(state, &modal.hops);
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            let color = if modal.hops.len() < 2 {
                Palette::AMBER
            } else if is_cross {
                Palette::BLUE
            } else {
                Palette::GREEN
            };
            ui.label(RichText::new("流量路径:").strong());
            ui.label(RichText::new(hint).color(color).strong());
        });

        ui.add_space(6.0);
        ui.label(RichText::new("节点顺序：").strong());

        let mut move_up: Option<usize> = None;
        let mut move_down: Option<usize> = None;
        let mut remove_idx: Option<usize> = None;

        egui::ScrollArea::vertical()
            .id_salt("chain_hops_scroll")
            .max_height(165.0)
            .show(ui, |ui| {
                if modal.hops.is_empty() {
                    ui.label(RichText::new("  暂无节点，请从下方列表添加").color(Palette::TEXT_MUTED));
                } else {
                    for (idx, hop_id) in modal.hops.iter().enumerate() {
                        let role = if idx == 0 {
                            "前置"
                        } else if idx + 1 == modal.hops.len() {
                            "落地"
                        } else {
                            "中继"
                        };
                        let label = match state.get_profile(*hop_id) {
                            Some(p) => format!(
                                "#{} [{}] {} · {} · {}",
                                idx + 1,
                                role,
                                p.name,
                                p.type_label(),
                                state.effective_core(p).display_name()
                            ),
                            None => format!("#{} [已删除节点]", idx + 1),
                        };
                        ui.horizontal(|ui| {
                            ui.label(label);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("✕").clicked() {
                                    remove_idx = Some(idx);
                                }
                                if ui
                                    .add_enabled(
                                        idx + 1 < modal.hops.len(),
                                        egui::Button::new("↓").small(),
                                    )
                                    .clicked()
                                {
                                    move_down = Some(idx);
                                }
                                if ui
                                    .add_enabled(idx > 0, egui::Button::new("↑").small())
                                    .clicked()
                                {
                                    move_up = Some(idx);
                                }
                            });
                        });
                    }
                }
            });

        if let Some(i) = move_up {
            modal.hops.swap(i, i - 1);
        }
        if let Some(i) = move_down {
            modal.hops.swap(i, i + 1);
        }
        if let Some(i) = remove_idx {
            modal.hops.remove(i);
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("添加节点：").strong());
            let filter_label = modal
                .picker_group_filter
                .and_then(|gid| state.get_group(gid))
                .map(|g| g.name.as_str())
                .unwrap_or("全部分组");
            egui::ComboBox::from_id_salt("chain_picker_group")
                .selected_text(filter_label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut modal.picker_group_filter, None, "全部分组");
                    for g in &state.groups {
                        ui.selectable_value(
                            &mut modal.picker_group_filter,
                            Some(g.id),
                            format!("{} [{}]", g.name, g.core.display_name()),
                        );
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut modal.picker_search)
                    .hint_text("搜索节点...")
                    .desired_width(180.0),
            );
        });

        ui.add_space(4.0);
        render_node_picker(ui, modal, state);

        ui.separator();
        ui.horizontal(|ui| {
            let can_save = !modal.name.trim().is_empty() && modal.hops.len() >= 2;
            if ui
                .add_enabled(can_save, egui::Button::new("💾 保存链式代理"))
                .clicked()
            {
                let mut next_state = state.clone();
                if let Some(edit_id) = modal.editing_id {
                    if let Some(p) = next_state.get_profile_mut(edit_id) {
                        p.name = modal.name.trim().to_string();
                        p.group_id = modal.target_group_id;
                        p.kind = ProfileKind::Chain(imobox_core::ChainConfig {
                            hops: modal.hops.clone(),
                        });
                        p.updated_at = chrono::Utc::now();
                    }
                } else {
                    let profile = Profile::new_chain(
                        modal.target_group_id,
                        modal.name.trim(),
                        modal.hops.clone(),
                    );
                    next_state.profiles.push(profile);
                }
                backend.send(BackendCmd::SaveState(next_state));
                saved = true;
            }
            if ui.button("取消").clicked() {
                saved = true;
            }
        });
    });

    keep_open && !saved
}

fn render_node_picker(ui: &mut Ui, modal: &mut ChainEditorModal, state: &AppState) {
    let query = modal.picker_search.trim().to_lowercase();
    egui::ScrollArea::vertical()
        .id_salt("chain_picker_scroll")
        .max_height(190.0)
        .show(ui, |ui| {
            for p in &state.profiles {
                if p.is_chain() {
                    continue;
                }
                if let Some(gf) = modal.picker_group_filter {
                    if p.group_id != gf {
                        continue;
                    }
                }
                if !query.is_empty()
                    && !p.name.to_lowercase().contains(&query)
                    && !p.endpoint_display().to_lowercase().contains(&query)
                {
                    continue;
                }

                let core = state.effective_core(p);
                let grp_name = state
                    .get_group(p.group_id)
                    .map(|g| g.name.as_str())
                    .unwrap_or("");
                ui.horizontal(|ui| {
                    if ui.small_button("+ 添加").clicked() {
                        modal.hops.push(p.id);
                    }
                    ui.label(format!(
                        "[{}] {}  ·  {} · {} · {}",
                        p.type_label(),
                        p.name,
                        p.endpoint_display(),
                        core.display_name(),
                        grp_name
                    ));
                });
            }
        });
}
