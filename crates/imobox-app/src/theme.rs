use egui::{Color32, CornerRadius, FontId, RichText, Stroke, TextStyle};

/// High-contrast modern light palette designed for zero-overhead crisp desktop readability.
pub struct Palette;

impl Palette {
    /// Soft cool canvas behind elevated cards
    pub const CANVAS_BG: Color32 = Color32::from_rgb(243, 246, 250); // #F3F6FA
    /// Pure white elevated surface (toolbar, cards, bottom dock)
    pub const SURFACE: Color32 = Color32::from_rgb(255, 255, 255); // #FFFFFF
    /// Subtle nested fill (search pill, log console, alternating table rows)
    pub const SURFACE_SUBTLE: Color32 = Color32::from_rgb(248, 250, 252); // #F8FAFC
    /// Hairline card & panel divider border
    pub const BORDER: Color32 = Color32::from_rgb(226, 232, 240); // #E2E8F0
    /// Interactive control border
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(203, 213, 225); // #CBD5E1

    /// Primary dark ink text
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(15, 23, 42); // #0F172A
    /// Secondary slate text (legible, calm)
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(100, 116, 139); // #64748B

    /// Deep emerald green (running / sing-box / low latency / success)
    pub const GREEN: Color32 = Color32::from_rgb(4, 120, 87); // #047857
    /// Solid button fill green (TUN active)
    pub const GREEN_BG: Color32 = Color32::from_rgb(5, 150, 105); // #059669
    /// Soft emerald pill background
    pub const GREEN_SOFT: Color32 = Color32::from_rgb(220, 252, 231); // #DCFCE7

    /// Deep cobalt blue (brand / selected / cross-core / info)
    pub const BLUE: Color32 = Color32::from_rgb(29, 78, 216); // #1D4ED8
    /// Solid button fill blue (system proxy active)
    pub const BLUE_BG: Color32 = Color32::from_rgb(37, 99, 235); // #2563EB
    /// Soft sky-blue pill background
    pub const BLUE_SOFT: Color32 = Color32::from_rgb(219, 234, 254); // #DBEAFE

    /// Deep violet (Xray / protocol badge)
    pub const PURPLE: Color32 = Color32::from_rgb(109, 40, 217); // #6D28D9
    /// Soft violet pill background
    pub const PURPLE_SOFT: Color32 = Color32::from_rgb(237, 233, 254); // #EDE9FE

    /// Deep amber (warnings / medium latency)
    pub const AMBER: Color32 = Color32::from_rgb(180, 83, 9); // #B45309
    /// Soft amber pill background
    pub const AMBER_SOFT: Color32 = Color32::from_rgb(254, 243, 199); // #FEF3C7

    /// Deep crimson (errors / timeout / missing)
    pub const RED: Color32 = Color32::from_rgb(185, 28, 28); // #B91C1C
    /// Soft crimson pill background
    pub const RED_SOFT: Color32 = Color32::from_rgb(254, 226, 226); // #FEE2E2

    /// Core log text (near-black charcoal)
    pub const LOG_CORE: Color32 = Color32::from_rgb(30, 41, 59); // #1E293B
    /// Inactive pill / toggle button background
    pub const BTN_OFF_BG: Color32 = Color32::from_rgb(233, 238, 245); // #E9EEF5
    /// Soft neutral badge background
    pub const SLATE_SOFT: Color32 = Color32::from_rgb(241, 245, 249); // #F1F5F9
}

/// Renders a lightweight rounded status/protocol pill with zero extra allocations.
pub fn pill_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.5).color(fg).strong());
        });
}

pub fn apply_light_theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);

    let mut visuals = egui::Visuals::light();
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(11);
    visuals.panel_fill = Palette::CANVAS_BG;
    visuals.window_fill = Palette::SURFACE;
    visuals.faint_bg_color = Palette::SURFACE_SUBTLE;
    visuals.extreme_bg_color = Palette::SURFACE;
    visuals.override_text_color = Some(Palette::TEXT_PRIMARY);

    visuals.window_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.selection.bg_fill = Palette::BLUE_SOFT;
    visuals.selection.stroke = Stroke::new(1.0_f32, Palette::BLUE);

    // Soft rounded widgets across all interaction states
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(9);
    visuals.widgets.noninteractive.bg_fill = Palette::SURFACE_SUBTLE;
    visuals.widgets.noninteractive.weak_bg_fill = Palette::SURFACE_SUBTLE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);

    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
    visuals.widgets.inactive.bg_fill = Palette::SURFACE;
    visuals.widgets.inactive.weak_bg_fill = Palette::SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER_STRONG);

    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(239, 246, 255); // #EFF6FF
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(239, 246, 255);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.1_f32, Color32::from_rgb(147, 197, 253)); // #93C5FD
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.corner_radius = CornerRadius::same(10);
    visuals.widgets.active.bg_fill = Palette::BLUE_SOFT;
    visuals.widgets.active.weak_bg_fill = Palette::BLUE_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, Palette::BLUE);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.corner_radius = CornerRadius::same(10);
    visuals.widgets.open.bg_fill = Color32::from_rgb(239, 246, 255);
    visuals.widgets.open.weak_bg_fill = Color32::from_rgb(239, 246, 255);
    visuals.widgets.open.bg_stroke = Stroke::new(1.1_f32, Palette::BLUE);

    ctx.set_visuals_of(egui::Theme::Light, visuals);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(18.0)),
        (TextStyle::Body, FontId::proportional(14.5)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
        (TextStyle::Small, FontId::proportional(12.5)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.combo_width = 160.0;
    ctx.set_style_of(egui::Theme::Light, style);
}
