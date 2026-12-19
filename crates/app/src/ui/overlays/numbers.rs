//! The "Numbers" card of both overlays: every counter is a text field.
//!
//! * A number is applied when the user presses Enter or leaves the field. A manual edit is one step
//!   of the undo history, so "Undo" takes it back.
//! * A field that is not being edited always shows the current value of the store (button, hotkey,
//!   HTTP API, undo, killer switch). A field that has the focus is left alone.
//! * The store repairs impossible numbers (more escapes than matches, ...), the fields then show
//!   what the store kept.

use dbd_core::{Snapshot, Store};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::MainView;
use crate::theme::*;

/// Longest number that can be typed (six digits).
const MAX_DIGITS: usize = 6;

/// One counter that can be typed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Field {
    StreakCurrent,
    StreakBest,
    StreakTotal,
    StreakEscapes,
    KillerCurrent,
    KillerBest,
    KillerMatches,
    KillerFourK,
    KillerKills,
}

impl Field {
    const ALL: [Field; 9] = [
        Field::StreakCurrent,
        Field::StreakBest,
        Field::StreakTotal,
        Field::StreakEscapes,
        Field::KillerCurrent,
        Field::KillerBest,
        Field::KillerMatches,
        Field::KillerFourK,
        Field::KillerKills,
    ];

    fn index(self) -> usize {
        self as usize
    }

    /// Value in the snapshot (streak: lifetime numbers, killer: the selected killer).
    fn read(self, snap: &Snapshot) -> u32 {
        let s = &snap.stats.lifetime;
        let k = snap.killer.selected_stats();
        match self {
            Field::StreakCurrent => s.current,
            Field::StreakBest => s.pb,
            Field::StreakTotal => s.total,
            Field::StreakEscapes => s.escapes,
            Field::KillerCurrent => k.current,
            Field::KillerBest => k.pb,
            Field::KillerMatches => k.total,
            Field::KillerFourK => k.four_k,
            Field::KillerKills => k.kills,
        }
    }

    /// Stores a typed value. Fields that only fit together with another one pull it along (more
    /// escapes than matches raise the matches); the store repairs the rest.
    fn write(self, store: &Store, v: u32) {
        match self {
            Field::StreakCurrent => store.edit_stats(|st| st.lifetime.current = v),
            Field::StreakBest => store.edit_stats(|st| st.lifetime.pb = v),
            Field::StreakTotal => store.edit_stats(|st| st.lifetime.total = v),
            Field::StreakEscapes => store.edit_stats(|st| {
                st.lifetime.escapes = v;
                st.lifetime.total = st.lifetime.total.max(v);
            }),
            Field::KillerCurrent => store.edit_killer_stats(|k| {
                k.current = v;
                k.four_k = k.four_k.max(v);
                k.total = k.total.max(k.four_k);
            }),
            Field::KillerBest => store.edit_killer_stats(|k| k.pb = v),
            Field::KillerMatches => store.edit_killer_stats(|k| k.total = v),
            Field::KillerFourK => store.edit_killer_stats(|k| {
                k.four_k = v;
                k.total = k.total.max(v);
            }),
            Field::KillerKills => store.edit_killer_stats(|k| {
                k.kills = v;
                k.total = k.total.max(v.div_ceil(4));
            }),
        };
    }
}

/// Text field and the value it showed when the user started editing.
struct NumberField {
    input: Entity<InputState>,
    /// The value this field stands for; a typed number is only applied if it differs.
    shown: u32,
}

/// The inputs of all "Numbers" cards, indexed by [`Field`].
pub(in crate::ui) struct NumberInputs {
    fields: [NumberField; 9],
}

impl NumberInputs {
    pub fn new(
        snap: &Snapshot,
        window: &mut Window,
        cx: &mut Context<MainView>,
        subs: &mut Vec<Subscription>,
    ) -> Self {
        let fields = Field::ALL.map(|f| {
            let shown = f.read(snap);
            let input = cx.new(|cx| InputState::new(window, cx).default_value(shown.to_string()).placeholder("0"));
            subs.push(cx.subscribe_in(&input, window, move |this: &mut MainView, state, ev: &InputEvent, window, cx| {
                match ev {
                    InputEvent::Change => {
                        // digits only, six at most
                        let text = state.read(cx).value().to_string();
                        let clean: String = text.chars().filter(char::is_ascii_digit).take(MAX_DIGITS).collect();
                        if clean != text {
                            state.update(cx, |st, cx| st.set_value(clean, window, cx));
                        }
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => this.commit_number(f, window, cx),
                    InputEvent::Focus => {}
                }
            }));
            NumberField { input, shown }
        });
        Self { fields }
    }

    pub fn input(&self, f: Field) -> &Entity<InputState> {
        &self.fields[f.index()].input
    }
}

impl MainView {
    /// Applies the number typed into `f` (Enter or focus lost) and shows what the store kept.
    fn commit_number(&mut self, f: Field, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.numbers.input(f).read(cx).value().to_string();
        let typed = text.trim().parse::<u32>().ok();
        let store = self.model.read(cx).store.clone();
        let field = &mut self.numbers.fields[f.index()];
        if let Some(v) = typed
            && v != field.shown
        {
            // from now on this is the value of the field, a second commit does nothing
            field.shown = v;
            f.write(&store, v);
        }
        self.sync_numbers(Some(f), window, cx);
        cx.notify();
    }

    /// Puts the values of the store into the fields that are not being edited (and into `force`,
    /// the field that was just committed).
    pub(in crate::ui) fn sync_numbers(&mut self, force: Option<Field>, window: &mut Window, cx: &mut Context<Self>) {
        let snap = self.model.read(cx).store.snapshot();
        for f in Field::ALL {
            let value = f.read(&snap);
            let field = &mut self.numbers.fields[f.index()];
            let editing = field.input.read(cx).focus_handle(cx).is_focused(window) && force != Some(f);
            if editing {
                continue;
            }
            field.shown = value;
            let text = value.to_string();
            if field.input.read(cx).value() != text.as_str() {
                field.input.update(cx, |st, cx| st.set_value(text, window, cx));
            }
        }
    }

    /// One editable counter: label on top, the text field under it.
    pub(in crate::ui) fn number_tile(&self, label: &'static str, f: Field, accent: bool) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_3()
            .rounded(px(RADIUS_MD))
            .bg(col(INSET))
            .child(
                div()
                    .px_1()
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(col(MUTED))
                    .child(label),
            )
            .child(
                Input::new(self.numbers.input(f))
                    .large()
                    // no orange focus ring: the caret shows where you type
                    .focus_bordered(false)
                    .bg(col(SURFACE))
                    .text_size(px(24.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(if accent { col(ACCENT) } else { col(TEXT) }),
            )
    }
}
