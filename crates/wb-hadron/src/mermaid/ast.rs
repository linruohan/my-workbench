//! Abstract Syntax Tree definitions for parsed Mermaid diagrams.

use std::collections::HashMap;

/// Supported high-level Mermaid diagram types.
#[derive(Debug, Clone, PartialEq)]
pub enum MermaidDiagram {
    Flowchart(FlowchartDiagram),
    Sequence(SequenceDiagram),
    Pie(PieDiagram),
    State(StateDiagram),
    Class(ClassDiagram),
    Raw {
        diagram_type: String,
        source: String,
    },
}

impl MermaidDiagram {
    /// Friendly display title of this diagram type.
    pub fn title(&self) -> &str {
        match self {
            MermaidDiagram::Flowchart(f) => match f.direction {
                Direction::TopDown => "流程图（上下）",
                Direction::LeftRight => "流程图（左右）",
                Direction::BottomTop => "流程图（下上）",
                Direction::RightLeft => "流程图（右左）",
            },
            MermaidDiagram::Sequence(_) => "时序图",
            MermaidDiagram::Pie(_) => "饼图",
            MermaidDiagram::State(_) => "状态图",
            MermaidDiagram::Class(_) => "类图",
            MermaidDiagram::Raw { diagram_type, .. } => diagram_type.as_str(),
        }
    }

    /// Summary metrics string, e.g. "7 个节点 · 3 条边"
    pub fn metrics_summary(&self) -> String {
        match self {
            MermaidDiagram::Flowchart(f) => {
                format!("{} 个节点 · {} 条边", f.nodes.len(), f.edges.len())
            }
            MermaidDiagram::Sequence(s) => {
                format!(
                    "{} 个参与者 · {} 条消息",
                    s.participants.len(),
                    s.messages.len()
                )
            }
            MermaidDiagram::Pie(p) => {
                format!("{} 块", p.slices.len())
            }
            MermaidDiagram::State(s) => {
                format!("{} 个状态 · {} 次转换", s.states.len(), s.transitions.len())
            }
            MermaidDiagram::Class(c) => {
                format!("{} 个类 · {} 条关系", c.classes.len(), c.relations.len())
            }
            MermaidDiagram::Raw { .. } => "Mermaid 图".to_string(),
        }
    }
}

/// Flowchart orientation direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    TopDown,
    LeftRight,
    BottomTop,
    RightLeft,
}

/// A parsed Flowchart/Graph diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FlowchartDiagram {
    pub direction: Direction,
    pub nodes: HashMap<String, MermaidNode>,
    pub node_order: Vec<String>,
    pub edges: Vec<MermaidEdge>,
    pub subgraphs: Vec<MermaidSubgraph>,
}

/// Node representation in a flowchart.
#[derive(Debug, Clone, PartialEq)]
pub struct MermaidNode {
    pub id: String,
    pub label: String,
    pub shape: NodeShape,
    pub subgraph_id: Option<String>,
}

/// Visual shape of a flowchart node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NodeShape {
    #[default]
    Rectangle, // [text]
    Rounded,       // (text)
    Stadium,       // ([text])
    Subroutine,    // [[text]]
    Cylinder,      // [(text)]
    Circle,        // ((text))
    DoubleCircle,  // (((text)))
    Diamond,       // {text}
    Hexagon,       // {{text}}
    Parallelogram, // [/text/] or [\text\]
    Trapezoid,     // [/text\] or [\text/]
}

/// Connection between two flowchart nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct MermaidEdge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub style: EdgeStyle,
}

/// Styling of a connector line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EdgeStyle {
    #[default]
    SolidArrow, // -->
    SolidLine,   // ---
    DottedArrow, // -.->
    DottedLine,  // -.-
    ThickArrow,  // ==>
    ThickLine,   // ===
}

/// Grouping subgraph container in a flowchart.
#[derive(Debug, Clone, PartialEq)]
pub struct MermaidSubgraph {
    pub id: String,
    pub title: String,
    pub node_ids: Vec<String>,
}

/// Parsed Sequence diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SequenceDiagram {
    pub auto_number: bool,
    pub participants: Vec<SequenceParticipant>,
    pub messages: Vec<SequenceMessage>,
    pub notes: Vec<SequenceNote>,
}

/// Participant or Actor in a sequence diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceParticipant {
    pub id: String,
    pub label: String,
    pub is_actor: bool,
}

/// Message exchange between sequence participants.
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceMessage {
    pub from: String,
    pub to: String,
    pub text: String,
    pub is_dotted: bool,
    pub is_arrow: bool,
    pub is_cross: bool,
}

/// Note attached to sequence lifelines.
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceNote {
    pub participants: Vec<String>,
    pub placement: NotePlacement,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotePlacement {
    Over,
    LeftOf,
    RightOf,
}

/// Parsed Pie chart diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PieDiagram {
    pub title: Option<String>,
    pub show_data: bool,
    pub slices: Vec<PieSlice>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PieSlice {
    pub label: String,
    pub value: f64,
}

/// Parsed State diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StateDiagram {
    pub states: HashMap<String, StateNode>,
    pub transitions: Vec<StateTransition>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StateNode {
    pub id: String,
    pub label: String,
    pub is_start: bool,
    pub is_end: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StateTransition {
    pub from: String,
    pub to: String,
    pub event: Option<String>,
}

/// Parsed Class diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassDiagram {
    pub classes: HashMap<String, ClassNode>,
    pub relations: Vec<ClassRelation>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClassNode {
    pub name: String,
    pub attributes: Vec<String>,
    pub methods: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClassRelation {
    pub from: String,
    pub to: String,
    pub relation_type: String,
    pub label: Option<String>,
}
