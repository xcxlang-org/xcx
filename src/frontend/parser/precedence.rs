#[derive(Debug, PartialOrd, PartialEq, Clone, Copy)]
pub enum Precedence {
    Lowest,
    Lambda,      // ->
    Assignment,  // =
    LogicalOr,   // OR, ||
    LogicalAnd,  // AND, &&
    Equals,      // == !=
    LessGreater, // > < >= <= HAS
    Sum,         // + -
    SetOp,       // UNION, INTERSECTION, DIFFERENCE, SYMMETRIC_DIFFERENCE, ∪, ∩, \, ⊕
    Product,     // * / %
    Power,       // ^
    Prefix,      // -x
    Concatenation, // ::
    Call,        // f(x)
    AsPrec,      // as
}
