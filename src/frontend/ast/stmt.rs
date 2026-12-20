use crate::intern::StringId;
use crate::error::Span;
use super::ty::Type;
use super::expr::Expr;
use super::argument::Argument;

#[derive(Debug, Clone, PartialEq)]
pub enum HaltLevel {
    Alert,
    Error,
    Fatal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HaltArm {
    pub level: HaltLevel,
    pub binding: Option<StringId>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForIterType {
    Range,
    Array,
    Set,
    Fiber,
    KeyValue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    VarDecl {
        is_const: bool,
        ty: Box<Type>,
        name: StringId,
        value: Option<Box<Expr>>,
    },
    Print(Box<Expr>),
    TerminalWrite(Box<Expr>),
    Input(StringId, Box<Type>),
    ExprStmt(Box<Expr>),
    If {
        condition: Box<Expr>,
        then_branch: Vec<Stmt>,
        else_ifs: Vec<(Box<Expr>, Vec<Stmt>)>,
        else_branch: Option<Vec<Stmt>>,
    },
    Match {
        value: Box<Expr>,
        arms: Vec<super::match_arm::MatchArm>,
        else_arm: Option<Vec<Stmt>>,

        target: Option<(bool, Box<Type>, StringId)>,

        value_ty: Type,
    },
    While {
        condition: Box<Expr>,
        body: Vec<Stmt>,
    },
    For {
        var_name: StringId,
        value_name: Option<StringId>,
        key_ty: Option<Box<Type>>,
        start: Box<Expr>,
        end: Box<Expr>,
        step: Option<Box<Expr>>,
        body: Vec<Stmt>,
        iter_type: ForIterType,
    },
    Break,
    Continue,
    Assign {
        name: StringId,
        value: Box<Expr>,
    },
    Halt {
        level: HaltLevel,
        message: Box<Expr>,
        code: Option<Box<Expr>>,
    },
    FunctionDef {
        name: StringId,
        params: Vec<(Type, StringId)>,
        return_type: Option<Box<Type>>,
        body: Vec<Stmt>,
    },
    Return(Option<Box<Expr>>),
    FunctionCallStmt {
        name: StringId,
        args: Vec<Argument>,
    },
    Include {
        path: StringId,
        alias: Option<StringId>,
    },
    JsonBind {
        json: Box<Expr>,
        path: Box<Expr>,
        target: StringId,
    },
    JsonInject {
        json: Box<Expr>,
        mapping: Box<Expr>,
        table: StringId,
    },
    FiberDef {
        name: StringId,
        params: Vec<(Type, StringId)>,
        return_type: Option<Box<Type>>,
        body: Vec<Stmt>,

        halt_arms: Vec<HaltArm>,
    },
    FiberDecl {
        inner_type: Option<Box<Type>>,    
        name: StringId,              
        fiber_name: StringId,        
        args: Vec<Argument>,
    },
    Yield {
        value: Box<Expr>,
        target: Option<StringId>,
    },
    YieldFrom(Box<Expr>),
    YieldVoid,
    DatabaseDecl {
        name: StringId,
        fields: Vec<(StringId, Box<Expr>)>,
    },
    NetRequestStmt {
        method: Box<Expr>,
        url: Box<Expr>,
        headers: Option<Box<Expr>>,
        body: Option<Box<Expr>>,
        timeout: Option<Box<Expr>>,
        binary: Option<Box<Expr>>,
        target: StringId,
    },
    Serve {
        name: StringId,
        port: Box<Expr>,
        host: Option<Box<Expr>>,
        workers: Option<Box<Expr>>,
        max_body: Option<Box<Expr>>,
        routes: Box<Expr>,

        before: Option<Box<Expr>>,

        route_hooks: Vec<(String, Vec<StringId>)>,
    },
    Wait(Box<Expr>),
    MultiVarDecl(Vec<Stmt>),
}
