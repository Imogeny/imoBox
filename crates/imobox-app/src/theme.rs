use egui::{Color32, FontId, TextStyle};

/// High-contrast deep color palette tuned for crisp Light mode readability.
pub struct Palette;

impl Palette {
    /// Primary dark ink text
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(17, 24, 39); // #111827
    /// Secondary dark slate text (clearly legible, not washed out)
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(75, 85, 99); // #4B5563
    /// Deep emerald green (running / sing-box / low latency / success)
    pub const GREEN: Color32 = Color32::from_rgb(4, 120, 87); // #047857
    /// Solid button fill green (TUN active)
    pub const GREEN_BG: Color32 = Color32::from_rgb(5, 150, 105); // #059669
    /// Deep cobalt blue (brand / selected / cross-core / info)
    pub const BLUE: Color32 = Color32::from_rgb(29, 78, 216); // #1D4ED8
    /// Solid button fill blue (system proxy active)
    pub const BLUE_BG: Color32 = Color32::from_rgb(37, 99, 235); // #2563EB
    /// Deep violet (Xray / protocol badge)
    pub const PURPLE: Color32 = Color32::from_rgb(109, 40, 217); // #6D28D9
    /// Deep amber-brown (warnings / medium latency) — high contrast on white!
    pub const AMBER: Color32 = Color32::from_rgb(180, 83, 9); // #B45309
    /// Deep crimson (errors / timeout / missing)
    pub const RED: Color32 = Color32::from_rgb(185, 28, 28); // #B91C1C
    /// Core log text (near-black charcoal)
    pub const LOG_CORE: Color32 = Color32::from_rgb(31, 41, 55); // #1F2937
    /// Inactive toggle button background
    pub const BTN_OFF_BG: Color32 = Color32::from_rgb(229, 231, 235); // #E5E7EB
}

pub fn apply_light_theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);

    let mut visuals = egui::Visuals::light();
    visuals.window_corner_radius = egui::CornerRadius::same(8);
    visuals.panel_fill = Color32::from_rgb(248, 250, 252);
    visuals.window_fill = Color32::from_rgb(252, 253, 255);
    visuals.faint_bg_color = Color32::from_rgb(241, 245, 249);
    visuals.extreme_bg_color = Color32::from_rgb(255, 255, 255);
    visuals.override_text_color = Some(Palette::TEXT_PRIMARY);
    visuals.selection.bg_fill = Color32::from_rgb(219, 234, 254);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, Palette::BLUE);
    visuals.widgets.inactive.bg_stroke =
        egui::Stroke::new(1.0_f32, Color32::from_rgb(100, 116, 139));
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.2_f32, Palette::TEXT_PRIMARY);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.5_f32, Palette::BLUE);
    ctx.set_visuals_of(egui::Theme::Light, visuals);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(19.0)),
        (TextStyle::Body, FontId::proportional(15.0)),
        (TextStyle::Button, FontId::proportional(15.0)),
        (TextStyle::Monospace, FontId::monospace(13.5)),
        (TextStyle::Small, FontId::proportional(13.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    ctx.set_style_of(egui::Theme::Light, style);
}
