//! The standalone app's AUDIO / MIDI panel, over the instrument: OUTPUT (device, channel pair) beside MIDI (input),
//! TIMING (sample rate, buffer size) below, and a line with what is running. Every choice applies at once. CLOSE,
//! Esc or a click outside closes it.

use crate::editor::{BLACK, LINE, TEXT};
use crate::zoom_ui;
use nih_plug::wrapper::standalone::control::{AudioMidiSettings, StandaloneControl, Status};
use nih_plug_egui::egui::{self, Align, Color32, ComboBox, Frame, Layout, Margin, Modal, RichText, Sense, Stroke, Vec2};

const COLUMN: f32 = 330.0;
const GAP: f32 = 36.0;
const WARN: Color32 = Color32::from_rgb(255, 176, 80);

/// Returns false when the panel should close.
pub fn show(ctx: &egui::Context, control: &StandaloneControl) -> bool {
    let status = control.status();
    let mut want = status.settings.clone();
    let mut close = false;

    let frame = Frame::new().fill(BLACK).stroke(Stroke::new(1.5_f32, LINE)).corner_radius(6.0).inner_margin(Margin::same(24));
    let modal = Modal::new(egui::Id::new("audio_panel")).frame(frame).show(ctx, |ui| {
        ui.set_width(2.0 * COLUMN + GAP);
        ui.style_mut().visuals.override_text_color = Some(TEXT);
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new("AUDIO / MIDI").size(20.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.button("CLOSE").clicked());
        });
        ui.add_space(12.0);
        ui.add_enabled_ui(!status.busy, |ui| rows(ui, &status, &mut want));
        ui.add_space(12.0);
        ui.label(running(&status));
        // always there, so the panel keeps its height
        ui.label(RichText::new(if status.message.is_empty() { " " } else { &status.message }).color(WARN));
    });

    if want != status.settings { control.apply(want); }
    !(close || modal.should_close())
}

fn rows(ui: &mut egui::Ui, status: &Status, want: &mut AudioMidiSettings) {
    let s = &status.settings;
    let choices = &status.choices;
    let device = choices.output(s);

    columns(
        ui,
        |ui| {
            section(ui, "OUTPUT");
            let default = match &choices.default_output {
                Some(d) => format!("System default ({})", d.name),
                None => "System default".into(),
            };
            let text = s.output_device.clone().unwrap_or_else(|| default.clone());
            field(ui, "Device", "device", text, |ui| {
                let mut pick = ui.selectable_label(s.output_device.is_none(), &default).clicked().then_some(None);
                for d in choices.outputs.iter().filter(|d| d.channels >= 2) {
                    if ui.selectable_label(s.output_device.as_ref() == Some(&d.name), &d.name).clicked() {
                        pick = Some(Some(d.name.clone()));
                    }
                }
                if let Some(name) = pick.filter(|n| *n != s.output_device) {
                    want.output_device = name;
                    want.first_channel = 0;
                }
            });
            field(ui, "Channels", "channels", pair(s.first_channel), |ui| {
                for first in pairs(device.map_or(2, |d| d.channels)) {
                    ui.selectable_value(&mut want.first_channel, first, pair(first));
                }
            });
        },
        |ui| {
            section(ui, "MIDI");
            field(ui, "Input", "midi", s.midi_input.clone().unwrap_or_else(|| "None".into()), |ui| {
                ui.selectable_value(&mut want.midi_input, None, "None");
                for name in &choices.midi_inputs {
                    ui.selectable_value(&mut want.midi_input, Some(name.clone()), name);
                }
            });
        },
    );
    ui.add_space(12.0);
    section(ui, "TIMING");
    columns(
        ui,
        |ui| {
            let text = s.sample_rate.map_or("Device's own".into(), |r| format!("{r} Hz"));
            field(ui, "Sample rate", "rate", text, |ui| {
                for &r in device.map_or(&[][..], |d| &d.sample_rates) {
                    ui.selectable_value(&mut want.sample_rate, Some(r), format!("{r} Hz"));
                }
            });
        },
        |ui| {
            field(ui, "Buffer size", "buffer", buffer(s.period_size, s.sample_rate), |ui| {
                for p in device.map_or(vec![], |d| d.period_sizes()) {
                    ui.selectable_value(&mut want.period_size, p, buffer(p, s.sample_rate));
                }
            });
        },
    );
}

fn columns(ui: &mut egui::Ui, left: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        ui.vertical(|ui| { ui.set_width(COLUMN); left(ui); });
        ui.vertical(|ui| { ui.set_width(COLUMN); right(ui); });
    });
}

/// A title with a rule to the right edge.
fn section(ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(RichText::new(title).size(zoom_ui::text(ui.ctx(), 12.0)).color(LINE));
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, LINE.gamma_multiply(0.45)));
    });
}

fn field(ui: &mut egui::Ui, caption: &str, id: &str, text: String, items: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.0);
    ui.label(caption);
    ui.spacing_mut().item_spacing.x = 8.0;
    ui.spacing_mut().interact_size.y = 30.0;
    ComboBox::from_id_salt(id).width(COLUMN).truncate().selected_text(text).show_ui(ui, |ui| {
        ui.style_mut().visuals.override_text_color = Some(TEXT);
        items(ui)
    });
}

fn pair(first: u32) -> String { format!("{} + {}", first + 1, first + 2) }

/// First channels of the pairs a device has.
fn pairs(channels: u32) -> impl Iterator<Item = u32> { (0..channels / 2).map(|i| 2 * i) }

fn buffer(samples: u32, rate: Option<u32>) -> String {
    match rate {
        Some(r) => format!("{samples} samples ({:.1} ms)", samples as f64 * 1000.0 / r as f64),
        None => format!("{samples} samples"),
    }
}

fn running(status: &Status) -> String {
    if status.busy { return "Switching…".into(); }
    if !status.running { return "No sound: no audio device is open".into(); }
    let s = &status.settings;
    let device = status.choices.output(s).map(|d| d.name.as_str()).or(s.output_device.as_deref()).unwrap_or("the system default");
    format!("Running on {device}, outputs {}", pair(s.first_channel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_pairs_and_labels() {
        assert_eq!(pairs(10).map(pair).collect::<Vec<_>>(), ["1 + 2", "3 + 4", "5 + 6", "7 + 8", "9 + 10"]);
        assert_eq!(pairs(3).count(), 1);
        assert_eq!(buffer(256, Some(44100)), "256 samples (5.8 ms)");
    }
}
