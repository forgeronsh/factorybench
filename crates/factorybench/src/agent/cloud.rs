//! placeholder
use super::{Agent, AgentIo, AgentOutcome, AgentRequest};
use crate::config::{ClaudeCfg, CloudCfg};
use anyhow::{Result, bail};
use async_trait::async_trait;

pub struct CloudAgent {
    _cloud: CloudCfg,
    _claude: ClaudeCfg,
}

impl CloudAgent {
    pub fn new(cloud: CloudCfg, claude: ClaudeCfg) -> Self {
        Self {
            _cloud: cloud,
            _claude: claude,
        }
    }
}

#[async_trait]
impl Agent for CloudAgent {
    fn name(&self) -> &str {
        "cloud"
    }
    async fn run(&self, _req: &AgentRequest, _io: &AgentIo) -> Result<AgentOutcome> {
        bail!("cloud agent not implemented yet")
    }
}
