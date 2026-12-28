//! Tool registry (sub-phase 2.4): name → executor mapping populated at
//! session start. In 2.4 every entry is a `StubTool`; Phase 3 replaces
//! them with real implementations without touching the dispatcher.

use std::collections::HashMap;
use std::sync::Arc;

use tools::{StubTool, Tool};

use super::schemas::ALL_TOOL_NAMES;

/// The session's tool executors, keyed by name.
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            tools: HashMap::new(),
        }
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.tools.keys().cloned().collect();
        names.sort();
        names
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Registry with all 16 catalog tools as stubs (2.4 scope decision).
pub fn stub_registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    for name in ALL_TOOL_NAMES {
        registry.register(Arc::new(StubTool::new(name)));
    }
    registry
}
