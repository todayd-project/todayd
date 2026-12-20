//! The agent's tool guides and skills (AGT-6, docs/areas/agent.md): what
//! it reads to learn how. They are the core's (`todayd_core::skills`),
//! since a template names a skill and a device must know its name; here
//! they meet the agent's tools.

pub use todayd_core::skills::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools;

    #[test]
    fn every_guide_and_skill_names_only_tools_there_are_and_every_tool_is_named() {
        for skill in all() {
            for tool in &skill.tools {
                assert!(tools::find(tool).is_some(), "{} names {tool}", skill.name);
            }
        }
        // A tool nothing names would never be offered.
        for tool in tools::names().filter(|t| *t != "read_skill") {
            assert!(all().iter().any(|s| s.tools.iter().any(|t| t == tool)), "nothing names {tool}");
        }
    }
}
