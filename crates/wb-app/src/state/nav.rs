//! 工作台左栏导航。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppNav {
    Today,
    Inbox,
    Done,
    Planner,
    Timed,
    Projects,
    Tags,
    Knowledge,
    Session,
    Settings,
}

impl AppNav {
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "今日",
            Self::Inbox => "收件箱",
            Self::Done => "已完成",
            Self::Planner => "计划",
            Self::Timed => "定时任务",
            Self::Projects => "项目",
            Self::Tags => "标签",
            Self::Knowledge => "知识库",
            Self::Session => "会话",
            Self::Settings => "设置",
        }
    }

    pub fn from_view_id(id: &str) -> Option<Self> {
        match id.trim().to_lowercase().as_str() {
            "today" => Some(Self::Today),
            "inbox" => Some(Self::Inbox),
            "done" => Some(Self::Done),
            "planner" => Some(Self::Planner),
            "timed" => Some(Self::Timed),
            "projects" => Some(Self::Projects),
            "tags" | "tag" => Some(Self::Tags),
            "knowledge" | "kb" => Some(Self::Knowledge),
            "agent" | "session" | "sessions" => Some(Self::Session),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Inbox => "inbox",
            Self::Done => "done",
            Self::Planner => "planner",
            Self::Timed => "timed",
            Self::Projects => "projects",
            Self::Tags => "tags",
            Self::Knowledge => "knowledge",
            Self::Session => "session",
            Self::Settings => "settings",
        }
    }
}
