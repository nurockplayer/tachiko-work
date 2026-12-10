use tachiko_workspace_engine::{IdGenerator, SemanticIdKind};

pub(super) struct OneIdGenerator(Option<String>);

impl OneIdGenerator {
    pub(super) fn new(id: &str) -> Self {
        Self(Some(id.to_owned()))
    }
}

impl IdGenerator for OneIdGenerator {
    fn generate(&mut self, _kind: SemanticIdKind) -> String {
        self.0.take().expect("one generated identity expected")
    }
}
