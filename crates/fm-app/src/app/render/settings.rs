//! Low-frequency configuration and diagnostic information belongs here, not in the save list.

use super::super::*;
use crate::preferences::{
    DateStyle, ImportTime, MAX_UI_SCALE, MIN_UI_SCALE, ThemeChoice, TimeStyle, WagePeriod, Zone,
};

#[derive(Clone, Copy)]
enum DisplayChange {
    Date(DateStyle),
    Time(TimeStyle),
    Zone(Zone),
    Seconds(bool),
    Imported(ImportTime),
    Theme(ThemeChoice),
    Scale(f64),
    Currency(&'static str),
    MoneyScale(f64),
    Wage(WagePeriod),
    AutoImport(bool),
    Reset,
}

impl FmScoutr {
    fn change_display(
        &mut self,
        change: DisplayChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut appearance_changed = false;
        let preferences = &mut self.display_preferences;
        match change {
            DisplayChange::Date(style) => preferences.date_style = style,
            DisplayChange::Time(style) => preferences.time_style = style,
            DisplayChange::Zone(zone) => preferences.zone = zone,
            DisplayChange::Seconds(seconds) => preferences.seconds = seconds,
            DisplayChange::Imported(style) => preferences.import_time = style,
            DisplayChange::Theme(theme) => {
                preferences.theme = theme;
                appearance_changed = true;
            }
            DisplayChange::Scale(scale) => {
                preferences.ui_scale = scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE);
                appearance_changed = true;
            }
            DisplayChange::Currency(code) => preferences.currency_code = code.to_owned(),
            DisplayChange::MoneyScale(scale) => preferences.money_scale = scale,
            DisplayChange::Wage(period) => preferences.wage_period = period,
            DisplayChange::AutoImport(enabled) => preferences.auto_import = enabled,
            DisplayChange::Reset => {
                *preferences = Preferences::default();
                appearance_changed = true;
            }
        }
        self.display_preferences_error =
            preferences::save_to(&self.display_preferences_path, preferences)
                .err()
                .map(|error| format!("Couldn't save these preferences: {error}"));
        if appearance_changed {
            apply_appearance(&self.display_preferences, window, cx);
        }
        if matches!(change, DisplayChange::AutoImport(true)) {
            self.maybe_auto_import(cx);
        }
        cx.notify();
    }

    fn display_choices(
        label: &'static str,
        id: &'static str,
        choices: impl IntoIterator<Item = (&'static str, bool, DisplayChange)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut buttons = h_flex().gap_2().flex_wrap().items_center();
        for (index, (name, selected, change)) in choices.into_iter().enumerate() {
            let button = Button::new((id, index)).small().label(name);
            let button = if selected {
                button.primary()
            } else {
                button.outline()
            };
            buttons = buttons.child(div().debug_selector(move || format!("{id}-{index}")).child(
                button.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.change_display(change, window, cx);
                })),
            ));
        }
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(label),
            )
            .child(buttons)
            .into_any_element()
    }

    pub(crate) fn render_date_time_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let prefs = self.display_preferences.clone();
        let date_choices = Self::display_choices(
            "Date format",
            "date-format",
            DateStyle::ALL.map(|style| {
                (
                    style.label(),
                    prefs.date_style == style,
                    DisplayChange::Date(style),
                )
            }),
            cx,
        );
        let time_choices = Self::display_choices(
            "Time format",
            "time-format",
            TimeStyle::ALL.map(|style| {
                (
                    style.label(),
                    prefs.time_style == style,
                    DisplayChange::Time(style),
                )
            }),
            cx,
        );
        let second_choices = Self::display_choices(
            "Seconds",
            "seconds-format",
            [
                ("Hidden", !prefs.seconds, DisplayChange::Seconds(false)),
                ("Show seconds", prefs.seconds, DisplayChange::Seconds(true)),
            ],
            cx,
        );
        let zone_choices = Self::display_choices(
            "Time zone for saved files",
            "zone-format",
            Zone::ALL.map(|zone| (zone.label(), prefs.zone == zone, DisplayChange::Zone(zone))),
            cx,
        );
        let import_choices = Self::display_choices(
            "Imported data timestamp",
            "import-format",
            ImportTime::ALL.map(|style| {
                (
                    style.label(),
                    prefs.import_time == style,
                    DisplayChange::Imported(style),
                )
            }),
            cx,
        );
        let import_example = match prefs.import_time {
            ImportTime::Relative => String::from("Data imported 2 days ago"),
            ImportTime::Exact => format!("Data imported {}", prefs.preview()),
        };
        let mut card = v_flex()
            .w_full()
            .gap_4()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(Glyph::CalendarClock).with_size(gpui_component::Size::Large))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.tr("Dates & time")),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Choose how dates and times appear in Scoutr. The game and your save files are not changed."),
            )
            .child(date_choices)
            .child(time_choices)
            .child(second_choices)
            .child(zone_choices)
            .child(import_choices)
            .child(
                v_flex()
                    .debug_selector(|| String::from("date-time-preview"))
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .bg(cx.theme().group_box)
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Preview"),
                    )
                    .child(format!(
                        "In-game: {}",
                        prefs.game_date(fm_core::Date { year: 2028, month: 7, day: 25 }),
                    ))
                    .child(format!("Last saved: {}", prefs.preview()))
                    .child(import_example),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Changes are saved automatically."),
                    )
                    .child(
                        Button::new("reset-date-time")
                            .small()
                            .ghost()
                            .label("Restore defaults")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.change_display(DisplayChange::Reset, window, cx);
                            })),
                    ),
            );
        if let Some(error) = &self.display_preferences_error {
            card = card.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        card.into_any_element()
    }

    /// Appearance and money choices share one page with dates: all of them are display-only.
    pub(crate) fn render_appearance_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use crate::preferences::{MAX_UI_SCALE, MIN_UI_SCALE, ThemeChoice};

        let prefs = self.display_preferences.clone();
        let theme_choices = Self::display_choices(
            "Theme",
            "theme-choice",
            ThemeChoice::ALL.map(|theme| {
                (
                    theme.label(),
                    prefs.theme == theme,
                    DisplayChange::Theme(theme),
                )
            }),
            cx,
        );
        let scale_values = [
            (0.75, "75%"),
            (0.90, "90%"),
            (1.0, "100%"),
            (1.10, "110%"),
            (1.25, "125%"),
            (1.50, "150%"),
        ];
        let scale_choices = Self::display_choices(
            "Interface scale",
            "ui-scale",
            scale_values.into_iter().map(|(scale, label)| {
                (
                    label,
                    (prefs.ui_scale - scale).abs() < 0.001,
                    DisplayChange::Scale(scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE)),
                )
            }),
            cx,
        );
        let auto_choices = Self::display_choices(
            "Automatic import",
            "auto-import",
            [
                ("Off", !prefs.auto_import, DisplayChange::AutoImport(false)),
                ("On", prefs.auto_import, DisplayChange::AutoImport(true)),
            ],
            cx,
        );
        v_flex()
            .w_full()
            .gap_4()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(Glyph::Settings).with_size(gpui_component::Size::Large))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.tr("Appearance & updates")),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Choose how Scoutr looks and whether a save the game writes is imported automatically."),
            )
            .child(theme_choices)
            .child(scale_choices)
            .child(auto_choices)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Automatic import reads the save in the background and adds a snapshot. \
                         It can take up to a minute and about 400 MB per snapshot.",
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn render_money_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use crate::preferences::WagePeriod;

        let prefs = self.display_preferences.clone();
        let currency_choices = Self::display_choices(
            "Currency",
            "currency-choice",
            [
                (
                    "Raw save units",
                    prefs.currency_code.is_empty(),
                    DisplayChange::Currency(""),
                ),
                (
                    "€",
                    prefs.currency_code == "€",
                    DisplayChange::Currency("€"),
                ),
                (
                    "£",
                    prefs.currency_code == "£",
                    DisplayChange::Currency("£"),
                ),
                (
                    "$",
                    prefs.currency_code == "$",
                    DisplayChange::Currency("$"),
                ),
                (
                    "EUR",
                    prefs.currency_code == "EUR",
                    DisplayChange::Currency("EUR"),
                ),
            ],
            cx,
        );
        let scale_choices = Self::display_choices(
            "Divide raw values by (with a currency chosen)",
            "money-scale",
            [
                (
                    "1 · as stored",
                    (prefs.money_scale - 1.0).abs() < f64::EPSILON,
                    DisplayChange::MoneyScale(1.0),
                ),
                (
                    "10",
                    (prefs.money_scale - 0.1).abs() < f64::EPSILON,
                    DisplayChange::MoneyScale(0.1),
                ),
                (
                    "100",
                    (prefs.money_scale - 0.01).abs() < f64::EPSILON,
                    DisplayChange::MoneyScale(0.01),
                ),
                (
                    "1,000",
                    (prefs.money_scale - 0.001).abs() < f64::EPSILON,
                    DisplayChange::MoneyScale(0.001),
                ),
            ],
            cx,
        );
        let wage_choices = Self::display_choices(
            "Wage period",
            "wage-period",
            WagePeriod::ALL.map(|period| {
                (
                    period.label(),
                    prefs.wage_period == period,
                    DisplayChange::Wage(period),
                )
            }),
            cx,
        );
        v_flex()
            .w_full()
            .gap_4()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(Glyph::Money).with_size(gpui_component::Size::Large))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.tr("Money & wages")),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Display only. Scoutr never converts or rewrites the raw values in your save."),
            )
            .child(currency_choices)
            .child(scale_choices)
            .child(wage_choices)
            .child(
                v_flex()
                    .debug_selector(|| String::from("money-preview"))
                    .gap_1()
                    .p_3()
                    .rounded_md()
                    .bg(cx.theme().group_box)
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Preview"),
                    )
                    .child(format!("Transfer value: {}", prefs.money(12_000_000)))
                    .child(format!("Wage: {}", prefs.wage(95_000))),
            )
            .into_any_element()
    }

    /// Language / Idioma selector card (English / Português).
    pub(crate) fn render_language_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.display_preferences.language;
        let mut buttons = h_flex().gap_2().items_center().flex_wrap();
        for (idx, lang) in Language::ALL.into_iter().enumerate() {
            let selected = current == lang;
            let btn = Button::new(("settings-lang", idx))
                .small()
                .label(lang.label());
            let btn = if selected {
                btn.primary()
            } else {
                btn.outline()
            };
            let code = lang.code();
            buttons = buttons.child(
                div()
                    .debug_selector(move || format!("settings-lang-{code}"))
                    .child(
                        btn.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.set_language(lang, cx);
                        })),
                    ),
            );
        }
        v_flex()
            .debug_selector(|| String::from("settings-language-card"))
            .w_full()
            .gap_3()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(Glyph::Settings).with_size(gpui_component::Size::Large))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(if current == Language::Portuguese {
                                format!("{} / Language", self.tr("Language"))
                            } else {
                                format!("{} / Idioma", self.tr("Language"))
                            }),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Choose the interface language / Escolha o idioma da interface."),
            )
            .child(buttons)
            .into_any_element()
    }

    /// Keep the lower-left corner quiet and give technical preferences one predictable home.
    pub(crate) fn render_settings_access(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let button = Button::new("settings-toggle")
            .small()
            .icon(Glyph::Settings)
            .label(self.tr("Settings"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.show_settings = !this.show_settings;
                cx.notify();
            }));
        let button = if self.show_settings {
            button.outline()
        } else {
            button.ghost()
        };
        div()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                div()
                    .debug_selector(|| String::from("settings-navigation"))
                    .child(button),
            )
            .into_any_element()
    }

    /// A quiet settings pane with only two everyday tasks: choose graphics and rescan them.
    /// Paths, imported snapshot counts and other implementation details are collapsed by default.
    pub(crate) fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let artwork_status = if self.graphics_ready {
            self.graphics.summary()
        } else {
            String::from("Checking installed graphics…")
        };
        let has_artwork = !artwork_status.starts_with("No ");
        let artwork_detail = self
            .graphics_folder
            .as_ref()
            .map(|path| format!("Using folder: {}", path.display()))
            .unwrap_or_else(|| {
                String::from("Searching standard Football Manager folders automatically")
            });
        let mut graphics = v_flex()
            .w_full()
            .gap_3()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(Icon::new(Glyph::Images).with_size(gpui_component::Size::Large))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.tr("Player photos & club logos")),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Scoutr uses graphics already installed on your computer. Missing images are shown as initials."),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(if self.graphics_ready && !has_artwork {
                        cx.theme().muted_foreground
                    } else {
                        cx.theme().foreground
                    })
                    .child(artwork_status),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("choose-graphics-folder")
                            .outline()
                            .icon(Glyph::FolderOpen)
                            .label("Choose folder")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.choose_graphics_folder(cx);
                            })),
                    )
                    .child(
                        Button::new("rescan-graphics")
                            .ghost()
                            .icon(Glyph::Refresh)
                            .label("Rescan")
                            .disabled(!self.graphics_ready)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.graphics_ready = false;
                                this.start_graphics_scan();
                                cx.notify();
                            })),
                    ),
            );
        if let Some(error) = &self.graphics_error {
            graphics = graphics.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }

        let mut storage = v_flex()
            .w_full()
            .gap_2()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(Icon::new(Glyph::Database).with_size(gpui_component::Size::Large))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.tr("Local data")),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Your saves stay on your computer. Imported player data is stored locally for faster browsing."),
            )
            .child(
                div()
                    .debug_selector(|| String::from("settings-details-toggle"))
                    .child(
                        Button::new("settings-advanced")
                            .small()
                            .ghost()
                            .icon(Glyph::Info)
                            .label(if self.show_advanced_settings {
                                "Hide technical details"
                            } else {
                                "Show technical details"
                            })
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.show_advanced_settings = !this.show_advanced_settings;
                                cx.notify();
                            })),
                    ),
            );
        if self.show_advanced_settings {
            storage = storage
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{} imported snapshots", self.snapshots.len())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("Catalog: {}", self.catalog_path.display())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(artwork_detail),
                );
            if let Some(error) = &self.catalog_error {
                storage = storage.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(error.clone()),
                );
            }
        }

        v_flex()
            .id("settings-scroll")
            .debug_selector(|| String::from("settings-panel"))
            .w_full()
            .h_full()
            .overflow_y_scroll()
            .gap_4()
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Button::new("settings-back")
                            .small()
                            .ghost()
                            .icon(Glyph::ArrowLeft)
                            .label(self.tr("Back"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.show_settings = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(self.tr("Settings")),
                    ),
            )
            .child(
                v_flex()
                    .max_w(px(760.))
                    .gap_3()
                    .child(self.render_date_time_settings(cx))
                    .child(self.render_appearance_settings(cx))
                    .child(self.render_money_settings(cx))
                    .child(self.render_language_settings(cx))
                    .child(self.render_live_bridge_settings(cx))
                    .child(graphics)
                    .child(storage)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(Icon::new(Glyph::Shield).with_size(gpui_component::Size::Small))
                            .child(format!(
                                "Scoutr v{} · All processing is local",
                                env!("CARGO_PKG_VERSION")
                            )),
                    ),
            )
            .into_any_element()
    }

    /// Live game bridge address, Fog of War mode and plugin/BepInEx installation doctor.
    pub(crate) fn render_live_bridge_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (status_text, connected) = self.manage.connection_summary();
        let fog_on = self.display_preferences.fog_of_war;
        let auto_poll = self.display_preferences.auto_poll_live;
        let probing = self.manage.probing_live;
        let doctor_running = self.manage.doctor_running;
        let setup_running = self.manage.setup_running;
        let launch_copied = self.manage.launch_option_copied;
        let setup_outcome = self.manage.setup_outcome.clone();

        let mut card = v_flex()
            .debug_selector(|| String::from("settings-live-bridge"))
            .w_full()
            .gap_3()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(Icon::new(Glyph::Shield).with_size(gpui_component::Size::Large))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(self.tr("Live game bridge")),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if connected {
                                cx.theme().success
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(status_text),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Connect directly to Football Manager through the FmAgent BepInEx plugin — no MCP client needed.",
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child("Bridge address (blank uses FM_BRIDGE_ADDR or 127.0.0.1:27127)"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .w(px(260.))
                                    .child(gpui_component::input::Input::new(&self.bridge_addr_input)),
                            )
                            .child(
                                Button::new("save-bridge-addr")
                                    .small()
                                    .outline()
                                    .label(self.tr("Save & Test"))
                                    .disabled(probing)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.save_bridge_addr_setting(cx);
                                    })),
                            )
                            .child(
                                Button::new("reset-bridge-addr")
                                    .small()
                                    .ghost()
                                    .label(self.tr("Use default"))
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.bridge_addr_input.update(cx, |input, cx| {
                                            input.set_value(String::new(), window, cx);
                                        });
                                        this.save_bridge_addr_setting(cx);
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child("Fog of War for save actions in Manage"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                {
                                    let btn = Button::new("settings-fog-off").small();
                                    let btn = if !fog_on { btn.primary() } else { btn.outline() };
                                    btn.label("Off · Full save data").on_click(cx.listener(
                                        |this, _: &ClickEvent, _, cx| {
                                            this.set_fog_of_war(false, cx);
                                        },
                                    ))
                                },
                            )
                            .child(
                                {
                                    let btn = Button::new("settings-fog-on").small();
                                    let btn = if fog_on { btn.primary() } else { btn.outline() };
                                    btn.label("On · Hide CA/PA & rivals").on_click(cx.listener(
                                        |this, _: &ClickEvent, _, cx| {
                                            this.set_fog_of_war(true, cx);
                                        },
                                    ))
                                },
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child("Auto-poll Live Bridge (5s)"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .debug_selector(|| String::from("settings-autopoll-toggle"))
                                    .child({
                                        let btn = Button::new("settings-autopoll-toggle").small();
                                        let btn = if auto_poll {
                                            btn.primary()
                                        } else {
                                            btn.outline()
                                        };
                                        btn.label(self.tr(if auto_poll {
                                            "Auto-poll · On"
                                        } else {
                                            "Auto-poll · Off"
                                        }))
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.set_auto_poll_live(
                                                !this.display_preferences.auto_poll_live,
                                                cx,
                                            );
                                        }))
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Refreshes live game connection state every 5 seconds on Manage and Home."),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child("Steam launch option (Linux / Proton)"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(cx.theme().group_box)
                                    .text_xs()
                                    .child(fm_mcp::setup::LAUNCH_OPTION),
                            )
                            .child(
                                Button::new("settings-copy-launch-opt")
                                    .small()
                                    .ghost()
                                    .label(if launch_copied {
                                        "Copied"
                                    } else {
                                        "Copy launch option"
                                    })
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            fm_mcp::setup::LAUNCH_OPTION.to_owned(),
                                        ));
                                        this.manage.launch_option_copied = true;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .debug_selector(|| String::from("settings-bridge-doctor"))
                            .child(
                                Button::new("settings-run-doctor")
                                    .small()
                                    .outline()
                                    .icon(Glyph::Refresh)
                                    .label(if doctor_running {
                                        "Checking setup…"
                                    } else {
                                        "Check Bridge Setup (Doctor)"
                                    })
                                    .disabled(doctor_running || setup_running)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.start_bridge_doctor(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("settings-setup-preview"))
                            .child(
                                Button::new("settings-setup-preview")
                                    .small()
                                    .outline()
                                    .label("Preview Plugin Setup")
                                    .disabled(setup_running || doctor_running)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.start_bridge_setup(true, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("settings-setup-install"))
                            .child(
                                Button::new("settings-setup-install")
                                    .small()
                                    .primary()
                                    .label(if setup_running {
                                        "Installing…"
                                    } else {
                                        "Install / Update Plugin"
                                    })
                                    .disabled(setup_running || doctor_running)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.start_bridge_setup(false, cx);
                                    })),
                            ),
                    )
                    .child(
                        Button::new("settings-open-manage")
                            .small()
                            .ghost()
                            .label("Open Manage Workspace")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.open_manage_view(cx);
                            })),
                    ),
            );

        if let Some((dry_run, result)) = setup_outcome {
            card = card.child(match result {
                Ok(steps) => {
                    let mut list = v_flex()
                        .debug_selector(|| String::from("settings-setup-steps"))
                        .gap_1()
                        .p_2()
                        .rounded_md()
                        .bg(cx.theme().group_box)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(if dry_run {
                                    "Plugin Setup Preview (no files written)"
                                } else {
                                    "Plugin Setup Completed"
                                }),
                        );
                    for step in steps {
                        list = list.child(
                            div()
                                .text_xs()
                                .text_color(if step.done {
                                    cx.theme().success
                                } else {
                                    cx.theme().muted_foreground
                                })
                                .child(format!(
                                    "{} {}",
                                    if step.done { "✓" } else { "•" },
                                    step.what
                                )),
                        );
                    }
                    list.into_any_element()
                }
                Err(error) => div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(format!("Setup failed: {error}"))
                    .into_any_element(),
            });
        }

        if !self.manage.doctor_checks.is_empty() {
            card = card.child(self.render_doctor_checks_list(cx));
        }

        card.into_any_element()
    }
}
