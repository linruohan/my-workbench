//! 旧 Agent 工作区与会话线程。

use super::*;

impl MemoryWorkbenchRepository {
    pub fn list_agent_workspaces(&self) -> Vec<AgentWorkspace> {
        let mut v: Vec<_> = self.agent_workspaces.values().cloned().collect();
        v.sort_by_key(|a| a.created_at);
        v
    }

    pub fn list_agent_threads(&self) -> Vec<AgentThread> {
        let mut v: Vec<_> = self.agent_threads.values().cloned().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        v
    }

    pub fn get_agent_thread(&self, id: &str) -> Option<&AgentThread> {
        self.agent_threads.get(id)
    }

    pub fn set_session_todos(&mut self, id: &str, todos: Vec<wb_domain::AgentSessionTodo>) -> bool {
        let Some(thread) = self.agent_threads.get_mut(id) else {
            return false;
        };
        if thread.session_todos == todos {
            return false;
        }
        thread.session_todos = todos;
        thread.updated_at = now_ms();
        self.touch();
        true
    }

    pub fn set_session_goal(
        &mut self,
        id: &str,
        goal: Option<wb_domain::AgentSessionGoal>,
    ) -> bool {
        let Some(thread) = self.agent_threads.get_mut(id) else {
            return false;
        };
        if thread.session_goal == goal {
            return false;
        }
        thread.session_goal = goal;
        thread.updated_at = now_ms();
        self.touch();
        true
    }

    pub fn set_thread_cwd(&mut self, id: &str, cwd: Option<String>) -> bool {
        let Some(thread) = self.agent_threads.get_mut(id) else {
            return false;
        };
        let cwd = cwd.and_then(|path| {
            let path = path.trim().to_string();
            if path.is_empty() { None } else { Some(path) }
        });
        if thread.cwd == cwd {
            return false;
        }
        thread.cwd = cwd;
        thread.updated_at = now_ms();
        self.touch();
        true
    }

    pub fn upsert_agent_thread(&mut self, thread: AgentThread) {
        self.agent_threads.insert(thread.id.clone(), thread);
        self.touch();
    }

    pub fn delete_agent_thread(&mut self, id: &str) {
        if self.agent_threads.remove(id).is_some() {
            self.record_tombstone(TombstoneKind::AgentThread, id);
        }
        self.agent_messages.retain(|_, m| m.thread_id != id);
        self.messages_by_thread.remove(id);
        self.agent_events.remove(id);
        self.touch_agent_messages_for(id);
    }

    pub fn upsert_agent_workspace(&mut self, ws: AgentWorkspace) {
        self.agent_workspaces.insert(ws.id.clone(), ws);
        self.touch();
    }
}
