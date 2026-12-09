//! The agent registry: which agents exist, in which order of preference.

use crate::{AgentAdapter, AgentDescriptor, Availability};
use continuum_core::AgentId;
use std::sync::Arc;

#[derive(Default, Clone)]
pub struct AgentRegistry {
    adapters: Vec<Arc<dyn AgentAdapter>>,
}

impl std::fmt::Debug for AgentRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.adapters.iter().map(|a| a.id().clone()))
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct AgentStatus {
    pub descriptor: AgentDescriptor,
    pub availability: Availability,
}

impl AgentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an adapter. Registration order is preference order.
    pub fn register(&mut self, adapter: Arc<dyn AgentAdapter>) -> &mut Self {
        self.adapters.push(adapter);
        self
    }

    pub fn get(&self, id: &AgentId) -> Option<Arc<dyn AgentAdapter>> {
        self.adapters.iter().find(|a| a.id() == id).cloned()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn AgentAdapter>> {
        self.adapters.iter()
    }

    pub async fn statuses(&self) -> Vec<AgentStatus> {
        let mut out = Vec::with_capacity(self.adapters.len());
        for adapter in &self.adapters {
            out.push(AgentStatus {
                descriptor: adapter.descriptor().clone(),
                availability: adapter.availability().await,
            });
        }
        out
    }
}
