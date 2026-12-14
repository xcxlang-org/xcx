use crate::intern::StringId;

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Const,   // const
    TypeI,   // i
    TypeF,   // f
    TypeS,   // s
    TypeB,   // b
    Array,   // array
    Set,     // set
    Map,     // map
    Date,    // date
    Table,   // table
    Database,// database
    Json,    // json
    Net,     // net
    Crypto,  // crypto
    Env,     // env
    Perf,    // perf
    Serve,   // serve
    Columns, // columns
    Rows,    // rows
    Schema,  // schema
    Data,    // data
    Empty,   // EMPTY
    TypeSetN, // N (Natural)
    TypeSetQ, // Q (Rational)
    TypeSetZ, // Z (Integers)
    TypeSetS, // S (Strings)
    TypeSetB, // B (Booleans)
    TypeSetC, // C (Chars)
    True,    // true
    False,   // false

    Identifier(StringId),
    IntLiteral(i64),
    FloatLiteral(f64),
    StringLiteral(StringId),
    RawBlock(StringId),

    If,      // if
    Then,    // then
    ElseIf,  // elseif, elif
    Else,    // else
    End,     // end
    Match,   // match
    When,    // when
    For,     // for
    In,      // in
    To,      // to
    While,   // while
    Do,      // do
    Break,   // break
    Continue, // continue
    And,     // AND, &&
    Or,      // OR, ||
    Pipe,    // | (match pattern alternative)
    Not,     // NOT, !!
    Has,     // HAS
    AtStep,  // @step
    AtAuto,  // @auto
    AtWait,  // @wait
    AtPk,    // @pk
    AtUnique, // @unique
    AtOptional, // @optional
    AtDefault, // @default
    AtFk,     // @fk
    AtBefore, // @before (per-route serve hook list)
    AtCode,  // @code (halt exit code)
    Halt,    // halt
    Alert,   // alert
    Error,   // error
    Fatal,   // fatal
    Terminal, // terminal
    Store,    // store
    Func,    // func
    Return,  // return
    Include, // include
    As,      // as
    Fiber,   // fiber
    Yield,   // yield
    
    Union,        // UNION, ∪
    Intersection, // INTERSECTION, ∩
    Difference,   // DIFFERENCE, / (in context)
    SymDifference, // SYMETRIC_DIFFERENCE, ⊕
    
    Random, // random
    Choice, // choice
    From,   // from

    Plus,       // +
    PlusPlus,   // ++
    Minus,      // -
    Star,       // *
    Slash,      // /
    Percent,    // %
    Caret,      // ^
    Equal,      // =
    EqualEqual, // ==
    BangEqual,  // !=
    Greater,    // >
    Less,       // <
    GreaterEqual, // >=
    LessEqual,    // <=
    GreaterQuestion, // >?
    Arrow,      // ->

    Colon,     // :
    Semicolon, // ;
    Bang,      // !
    GreaterBang, // >! (Print)
    LeftParen,  // (
    RightParen, // )
    LeftBrace,  // {
    RightBrace, // }
    LeftBracket, // [
    RightBracket, // ]
    Comma,      // ,
    DoubleComma, // ,,
    DoubleColon, // ::
    Dot,        // .
    Bridge,     // <-> or <=>
    
    Tag(StringId),
    EOF,
    Unknown(char),
}
