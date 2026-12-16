//! Pure history provenance target descriptors and projection traits shared
//! between `varyai-protocol-bridge` and `cc_switch_lib::proxy::security::history_provenance`.

use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DlpHistoryLeafField {
    OutputText,
    ReasoningSummary,
    ReasoningContent,
    CallReasoning,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DlpHistoryTarget {
    ChatContent {
        message_index: usize,
    },
    ChatReasoning {
        message_index: usize,
    },
    ResponsesLeaf {
        input_index: usize,
        field: DlpHistoryLeafField,
        part_index: usize,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DlpHistorySeparator {
    None,
    Newline,
    DoubleNewline,
}

impl DlpHistorySeparator {
    pub fn text(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Newline => "\n",
            Self::DoubleNewline => "\n\n",
        }
    }
}

pub trait HistoryTrace {
    type Source;

    fn push(&mut self, source: &Self::Source, separator: DlpHistorySeparator);
    fn append(&mut self, other: Self, separator: DlpHistorySeparator);
    fn invalidate(&mut self);
    fn failed(&self) -> bool;
}

pub trait HistoryMapping {
    type Trace: HistoryTrace;

    fn record_trace(&mut self, target: DlpHistoryTarget, trace: Self::Trace);
    fn take_trace(&mut self, target: DlpHistoryTarget) -> Option<Self::Trace>;
    fn remove(&mut self, target: DlpHistoryTarget);
    fn remap_chat_targets(&mut self, map: impl Fn(usize) -> Option<usize>);
    fn seal_chat_targets(&mut self, body: &Value) -> bool;
    fn valid(&self) -> bool;
    fn failed(&self) -> bool;
}

pub trait HistoryProjection {
    type Source;
    type Trace: HistoryTrace<Source = Self::Source>;
    type Mapping: HistoryMapping<Trace = Self::Trace>;

    fn consumed_body_matches(&self, body: &Value) -> bool;
    fn mapping(&self) -> Option<Self::Mapping>;
    fn trace(&self) -> Option<Self::Trace>;
    fn source_for_responses_leaf(
        &self,
        input_index: usize,
        field: DlpHistoryLeafField,
        part_index: usize,
    ) -> Option<Self::Source>;
}

/// Zero-sized no-op projection used when history provenance tracking is inactive.
pub struct NoopHistoryProjection;

pub struct NoopHistoryTrace;

pub struct NoopHistoryMapping;

impl HistoryTrace for NoopHistoryTrace {
    type Source = ();
    fn push(&mut self, _: &(), _: DlpHistorySeparator) {}
    fn append(&mut self, _: Self, _: DlpHistorySeparator) {}
    fn invalidate(&mut self) {}
    fn failed(&self) -> bool {
        false
    }
}

impl HistoryMapping for NoopHistoryMapping {
    type Trace = NoopHistoryTrace;
    fn record_trace(&mut self, _: DlpHistoryTarget, _: Self::Trace) {}
    fn take_trace(&mut self, _: DlpHistoryTarget) -> Option<Self::Trace> {
        None
    }
    fn remove(&mut self, _: DlpHistoryTarget) {}
    fn remap_chat_targets(&mut self, _: impl Fn(usize) -> Option<usize>) {}
    fn seal_chat_targets(&mut self, _: &Value) -> bool {
        false
    }
    fn valid(&self) -> bool {
        false
    }
    fn failed(&self) -> bool {
        false
    }
}

impl HistoryProjection for NoopHistoryProjection {
    type Source = ();
    type Trace = NoopHistoryTrace;
    type Mapping = NoopHistoryMapping;

    fn consumed_body_matches(&self, _: &Value) -> bool {
        false
    }
    fn mapping(&self) -> Option<Self::Mapping> {
        None
    }
    fn trace(&self) -> Option<Self::Trace> {
        None
    }
    fn source_for_responses_leaf(
        &self,
        _: usize,
        _: DlpHistoryLeafField,
        _: usize,
    ) -> Option<Self::Source> {
        None
    }
}
