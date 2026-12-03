//! Saving the Players filter under a name, applying a saved one and deleting it.

use super::*;
use crate::saved_filters::SavedFilter;

impl FmScoutr {
    /// Save the inputs and toggles as they stand under the typed name, replacing a filter
    /// already saved under it. An empty name saves nothing.
    pub(super) fn save_current_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.saved_filter_name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let mut filter = SavedFilter::new(
            &name,
            &self.inputs.texts(cx),
            self.my_club_filter,
            self.shortlist_filter,
        );
        filter.same_gender = self.same_gender_filter;
        self.saved_filters.save(filter);
        self.write_saved_filters();
        self.saved_filter_name
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    /// Put a saved filter's text back in every input, clearing the ones it does not hold, set
    /// its toggles and open the groups that now hold values.
    pub(super) fn apply_saved_filter(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(filter) = self.saved_filters.get(name).cloned() else {
            return;
        };
        let texts = filter.texts();
        for (state, text) in self.inputs.states().into_iter().zip(texts.iter()) {
            let text = text.clone();
            state.update(cx, |state, cx| state.set_value(text, window, cx));
        }
        self.show_ability_filters |= texts[3..7].iter().any(|text| !text.is_empty());
        self.show_more_filters |= texts[7..13].iter().any(|text| !text.is_empty());
        self.my_club_filter = filter.my_club;
        self.shortlist_filter = filter.shortlist;
        self.same_gender_filter = filter.same_gender;
        self.refilter(cx);
    }

    pub(super) fn delete_saved_filter(&mut self, name: &str, cx: &mut Context<Self>) {
        self.saved_filters.remove(name);
        self.write_saved_filters();
        cx.notify();
    }

    fn write_saved_filters(&mut self) {
        self.saved_filters_error =
            crate::saved_filters::save_to(&self.saved_filters_path, &self.saved_filters)
                .err()
                .map(|error| format!("Could not save the saved filters: {error}"));
    }
}
