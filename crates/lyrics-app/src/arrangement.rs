#[derive(Clone)]
pub(crate) struct ArrangementSection {
    pub(crate) id: String,
    pub(crate) section_type: String,
    pub(crate) label: String,
    pub(crate) chordpro: String,
    pub(crate) component_id: Option<usize>,
    pub(crate) locked: bool,
}

#[derive(Clone)]
pub(crate) struct ArrangementComponent {
    pub(crate) id: usize,
    pub(crate) section_type: String,
    pub(crate) label: String,
    pub(crate) chordpro: String,
    pub(crate) locked: bool,
}

pub(crate) struct ArrangementCardResult {
    pub(crate) remove: bool,
    pub(crate) changed: bool,
    pub(crate) magic_source: Option<usize>,
}

#[derive(Clone)]
pub(crate) enum ArrangementDragPayload {
    Component(usize),
    Section(usize),
}
