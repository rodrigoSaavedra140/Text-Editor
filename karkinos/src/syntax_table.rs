//! Resaltado léxico guiado por tablas.
//!
//! Cada lenguaje se describe con un [`LangSpec`] (palabras clave, tipos,
//! comentarios, comillas, sigilos) y un único tokenizador genérico,
//! [`tokenize`], lo interpreta. Agregar un lenguaje es agregar una tabla,
//! sin código nuevo ni dependencias, así que el arranque no cambia.
//!
//! Como el resto de los tokenizadores del editor, trabaja línea por línea:
//! un comentario de bloque o un string que sigue en la línea siguiente
//! solo se colorea en la línea donde empieza.

use crate::syntax::TokenType;
use std::ops::Range;

/// Descripción léxica de un lenguaje.
pub struct LangSpec {
    /// Nombre visible (barra de estado).
    pub name: &'static str,
    /// Prefijos de comentario de línea. El primero es el que usa
    /// "comentar línea".
    pub line_comments: &'static [&'static str],
    /// Comentarios de bloque (apertura, cierre).
    pub block_comments: &'static [(&'static str, &'static str)],
    /// Caracteres que abren y cierran un string.
    pub quotes: &'static [u8],
    pub keywords: &'static [&'static str],
    pub types: &'static [&'static str],
    /// Palabras clave sin distinguir mayúsculas (Dockerfile, CMake…).
    pub case_insensitive: bool,
    /// Caracteres válidos dentro de un identificador además de
    /// letras, dígitos y `_` (por ejemplo `-` y `?` en Clojure).
    pub ident_extra: &'static [u8],
    /// Prefijos de variable o anotación (`$x`, `@x`): se pintan como tipo.
    pub sigils: &'static [u8],
    /// `#region` y similares al principio de la línea: palabra clave.
    pub directive_prefix: Option<u8>,
    /// Un comentario de línea de un solo carácter (`#`) solo cuenta al
    /// principio de una palabra (Shell, YAML: `a#b` no es comentario).
    pub comment_needs_space: bool,
    /// Separadores de clave al principio de la línea (`key:`, `key =`):
    /// la clave se pinta como tipo (YAML, TOML, INI, Makefile).
    pub key_separators: &'static [u8],
    /// Una línea `[sección]` se pinta como palabra clave (TOML, INI).
    pub sections: bool,
    /// Los identificadores en PascalCase se pintan como tipo.
    pub pascal_types: bool,
}

/// Valores neutros para completar cada tabla con `..BASE`.
pub const BASE: LangSpec = LangSpec {
    name: "",
    line_comments: &[],
    block_comments: &[],
    quotes: b"\"'",
    keywords: &[],
    types: &[],
    case_insensitive: false,
    ident_extra: &[],
    sigils: &[],
    directive_prefix: None,
    comment_needs_space: false,
    key_separators: &[],
    sections: false,
    pascal_types: false,
};

/// Tokeniza una línea según la tabla. Los rangos cubren la línea entera,
/// en orden, y siempre caen en límites de carácter UTF-8.
pub fn tokenize(line: &str, spec: &LangSpec) -> Vec<(Range<usize>, TokenType)> {
    let mut out = Tokens(Vec::new());
    let bytes = line.as_bytes();
    let len = bytes.len();
    let lead = len - line.trim_start().len();
    let mut i = 0;

    if lead > 0 {
        out.push(0..lead, TokenType::Normal);
        i = lead;
    }

    // `[sección]` ocupa la línea entera.
    if spec.sections {
        let trimmed = line.trim();
        if trimmed.len() >= 2 && trimmed.starts_with('[') && trimmed.ends_with(']') {
            out.push(lead..lead + trimmed.len(), TokenType::Keyword);
            if lead + trimmed.len() < len {
                out.push(lead + trimmed.len()..len, TokenType::Normal);
            }
            return out.0;
        }
    }

    // Clave al principio de la línea (después de un `- ` de lista YAML).
    if !spec.key_separators.is_empty() {
        let mut k = i;
        if bytes.get(k) == Some(&b'-') && bytes.get(k + 1) == Some(&b' ') {
            k += 2;
        }
        if let Some(end) = key_end(bytes, k, spec.key_separators) {
            if k > i {
                out.push(i..k, TokenType::Normal);
            }
            out.push(k..end, TokenType::Type);
            i = end;
        }
    }

    while i < len {
        let b = bytes[i];
        let rest = &line[i..];

        if let Some(end) = block_comment_end(rest, spec) {
            out.push(i..i + end, TokenType::Comment);
            i += end;
            continue;
        }

        if starts_line_comment(bytes, i, rest, spec) {
            out.push(i..len, TokenType::Comment);
            break;
        }

        if spec.directive_prefix == Some(b) && i == lead {
            let end = scan_while(bytes, i + 1, |c| c.is_ascii_alphabetic());
            if end > i + 1 {
                out.push(i..end, TokenType::Keyword);
                i = end;
                continue;
            }
        }

        if spec.sigils.contains(&b) {
            if let Some(end) = sigil_end(bytes, i, spec) {
                out.push(i..end, TokenType::Type);
                i = end;
                continue;
            }
        }

        if spec.quotes.contains(&b) {
            let end = string_end(bytes, i);
            out.push(i..end, TokenType::StringLiteral);
            i = end;
            continue;
        }

        if b.is_ascii_digit() {
            let end = number_end(bytes, i);
            out.push(i..end, TokenType::Number);
            i = end;
            continue;
        }

        if b.is_ascii_alphabetic() || b == b'_' {
            let end = scan_while(bytes, i, |c| is_ident_byte(c, spec));
            let word = &line[i..end];
            out.push(i..end, classify(word, spec));
            i = end;
            continue;
        }

        // Cualquier otro carácter, entero aunque sea multibyte.
        let width = rest.chars().next().map_or(1, char::len_utf8);
        out.push(i..i + width, TokenType::Normal);
        i += width;
    }

    out.0
}

/// Acumulador que une tramos `Normal` contiguos en uno solo.
struct Tokens(Vec<(Range<usize>, TokenType)>);

impl Tokens {
    fn push(&mut self, range: Range<usize>, kind: TokenType) {
        if kind == TokenType::Normal {
            if let Some((last, TokenType::Normal)) = self.0.last_mut() {
                if last.end == range.start {
                    last.end = range.end;
                    return;
                }
            }
        }
        self.0.push((range, kind));
    }
}

fn is_ident_byte(c: u8, spec: &LangSpec) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || spec.ident_extra.contains(&c)
}

fn scan_while(bytes: &[u8], mut i: usize, pred: impl Fn(u8) -> bool) -> usize {
    while i < bytes.len() && pred(bytes[i]) {
        i += 1;
    }
    i
}

fn classify(word: &str, spec: &LangSpec) -> TokenType {
    let matches = |list: &[&str]| {
        if spec.case_insensitive {
            list.iter().any(|k| k.eq_ignore_ascii_case(word))
        } else {
            list.contains(&word)
        }
    };
    if matches(spec.keywords) {
        TokenType::Keyword
    } else if matches(spec.types) || (spec.pascal_types && crate::syntax::is_pascal_case(word)) {
        TokenType::Type
    } else {
        TokenType::Normal
    }
}

/// Fin de la clave que empieza en `start` si la sigue un separador.
/// `:` cuenta solo si después viene espacio, fin de línea o `=` (así
/// `http://` no es una clave); `=` admite un modificador previo de
/// Makefile (`?=`, `+=`, `:=`, `!=`).
fn key_end(bytes: &[u8], start: usize, separators: &[u8]) -> Option<usize> {
    let end = scan_while(bytes, start, |c| {
        c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')
    });
    if end == start {
        return None;
    }
    let mut j = scan_while(bytes, end, |c| c == b' ' || c == b'\t');
    if separators.contains(&b'=') && matches!(bytes.get(j), Some(b'?' | b'+' | b':' | b'!')) && bytes.get(j + 1) == Some(&b'=') {
        j += 1;
    }
    match bytes.get(j) {
        Some(b'=') if separators.contains(&b'=') => Some(end),
        Some(b':') if separators.contains(&b':') => match bytes.get(j + 1) {
            None | Some(b' ' | b'\t' | b'=') => Some(end),
            _ => None,
        },
        _ => None,
    }
}

/// Largo del comentario de bloque que empieza en `rest`, si empieza uno.
/// Si no se cierra en la línea, llega hasta el final.
fn block_comment_end(rest: &str, spec: &LangSpec) -> Option<usize> {
    spec.block_comments.iter().find_map(|(open, close)| {
        if !rest.starts_with(open) {
            return None;
        }
        Some(match rest[open.len()..].find(close) {
            Some(pos) => open.len() + pos + close.len(),
            None => rest.len(),
        })
    })
}

fn starts_line_comment(bytes: &[u8], i: usize, rest: &str, spec: &LangSpec) -> bool {
    spec.line_comments.iter().any(|prefix| {
        rest.starts_with(prefix)
            && !(spec.comment_needs_space
                && prefix.len() == 1
                && i > 0
                && !bytes[i - 1].is_ascii_whitespace())
    })
}

/// Fin de una variable con sigilo: `$x`, `@x`, `$1`, `${x}`.
fn sigil_end(bytes: &[u8], i: usize, spec: &LangSpec) -> Option<usize> {
    match bytes.get(i + 1) {
        Some(b'{') if bytes[i] == b'$' => {
            let close = bytes[i + 2..].iter().position(|&c| c == b'}');
            Some(close.map_or(bytes.len(), |p| i + 2 + p + 1))
        }
        Some(&c) if c.is_ascii_alphanumeric() || c == b'_' => {
            Some(scan_while(bytes, i + 1, |c| is_ident_byte(c, spec)))
        }
        _ => None,
    }
}

/// Fin de un string que abre en `start`, con escapes `\`. Sin cierre,
/// llega al final de la línea. Los saltos son de bytes ASCII, así que el
/// fin siempre cae en un límite de carácter.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            c if c == quote => return i + 1,
            _ => i += 1,
        }
    }
    // Con `\` al final el salto de 2 se pasa del largo.
    i.min(bytes.len())
}

/// Fin de un número: hexadecimal/binario/octal, decimales, exponente y
/// sufijos (`1.5e3`, `0x1F`, `10u8`).
fn number_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    if bytes[start] == b'0' && matches!(bytes.get(i), Some(b'x' | b'X' | b'b' | b'B' | b'o' | b'O')) {
        i = scan_while(bytes, i + 1, |c| c.is_ascii_hexdigit() || c == b'_');
    } else {
        i = scan_while(bytes, i, |c| c.is_ascii_digit() || c == b'_');
        if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i = scan_while(bytes, i + 1, |c| c.is_ascii_digit() || c == b'_');
        }
    }
    scan_while(bytes, i, |c| c.is_ascii_alphanumeric() || c == b'_')
}

// -----------------------------------------------------------------------------
// Tablas
// -----------------------------------------------------------------------------

const C_COMMENTS: &[&str] = &["//"];
const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];
const HASH: &[&str] = &["#"];

pub const PYTHON: LangSpec = LangSpec {
    name: "Python",
    line_comments: HASH,
    keywords: &[
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "case", "class",
        "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if",
        "import", "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return",
        "self", "try", "while", "with", "yield",
    ],
    types: &[
        "int", "float", "str", "bool", "bytes", "list", "dict", "set", "tuple", "object", "type",
        "complex", "frozenset", "bytearray", "range", "Exception",
    ],
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const GO: LangSpec = LangSpec {
    name: "Go",
    line_comments: C_COMMENTS,
    block_comments: C_BLOCK,
    quotes: b"\"'`",
    keywords: &[
        "break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough",
        "for", "func", "go", "goto", "if", "import", "interface", "map", "package", "range",
        "return", "select", "struct", "switch", "type", "var", "nil", "true", "false", "iota",
    ],
    types: &[
        "bool", "byte", "complex64", "complex128", "error", "float32", "float64", "int", "int8",
        "int16", "int32", "int64", "rune", "string", "uint", "uint8", "uint16", "uint32", "uint64",
        "uintptr", "any",
    ],
    pascal_types: true,
    ..BASE
};

pub const SHELL: LangSpec = LangSpec {
    name: "Shell",
    line_comments: HASH,
    quotes: b"\"'`",
    keywords: &[
        "if", "then", "else", "elif", "fi", "case", "esac", "for", "while", "until", "do", "done",
        "in", "function", "select", "return", "exit", "break", "continue", "local", "export",
        "readonly", "declare", "typeset", "unset", "shift", "source", "alias", "eval", "exec",
        "set", "trap", "true", "false", "echo", "printf", "read", "cd", "test",
    ],
    sigils: b"$",
    comment_needs_space: true,
    ..BASE
};

pub const TOML: LangSpec = LangSpec {
    name: "TOML",
    line_comments: HASH,
    keywords: &["true", "false", "inf", "nan"],
    key_separators: b"=",
    sections: true,
    ..BASE
};

pub const YAML: LangSpec = LangSpec {
    name: "YAML",
    line_comments: HASH,
    keywords: &["true", "false", "null", "yes", "no", "on", "off", "True", "False", "Null", "~"],
    key_separators: b":",
    comment_needs_space: true,
    ..BASE
};

pub const RUBY: LangSpec = LangSpec {
    name: "Ruby",
    line_comments: HASH,
    quotes: b"\"'`",
    keywords: &[
        "BEGIN", "END", "alias", "and", "begin", "break", "case", "class", "def", "defined?", "do",
        "else", "elsif", "end", "ensure", "false", "for", "if", "in", "module", "next", "nil",
        "not", "or", "redo", "rescue", "retry", "return", "self", "super", "then", "true", "undef",
        "unless", "until", "when", "while", "yield", "require", "require_relative", "include",
        "extend", "attr_reader", "attr_writer", "attr_accessor", "puts", "raise", "private",
        "protected", "public", "lambda", "proc",
    ],
    ident_extra: b"?!",
    sigils: b"@$",
    pascal_types: true,
    ..BASE
};

pub const PHP: LangSpec = LangSpec {
    name: "PHP",
    line_comments: &["//", "#"],
    block_comments: C_BLOCK,
    keywords: &[
        "abstract", "and", "array", "as", "break", "callable", "case", "catch", "class", "clone",
        "const", "continue", "declare", "default", "do", "echo", "else", "elseif", "empty",
        "enddeclare", "endfor", "endforeach", "endif", "endswitch", "endwhile", "enum", "extends",
        "final", "finally", "fn", "for", "foreach", "function", "global", "goto", "if",
        "implements", "include", "include_once", "instanceof", "insteadof", "interface", "isset",
        "list", "match", "namespace", "new", "or", "print", "private", "protected", "public",
        "readonly", "require", "require_once", "return", "static", "switch", "throw", "trait",
        "try", "unset", "use", "var", "while", "xor", "yield", "true", "false", "null", "php",
    ],
    types: &["int", "float", "string", "bool", "void", "mixed", "object", "iterable", "never", "self"],
    sigils: b"$",
    pascal_types: true,
    ..BASE
};

pub const CSHARP: LangSpec = LangSpec {
    name: "C#",
    line_comments: C_COMMENTS,
    block_comments: C_BLOCK,
    keywords: &[
        "abstract", "as", "async", "await", "base", "break", "case", "catch", "checked", "class",
        "const", "continue", "default", "delegate", "do", "else", "enum", "event", "explicit",
        "extern", "false", "finally", "fixed", "for", "foreach", "get", "goto", "if", "implicit",
        "in", "init", "interface", "internal", "is", "lock", "namespace", "new", "null", "operator",
        "out", "override", "params", "partial", "private", "protected", "public", "readonly",
        "record", "ref", "return", "sealed", "set", "sizeof", "stackalloc", "static", "struct",
        "switch", "this", "throw", "true", "try", "typeof", "unchecked", "unsafe", "using", "var",
        "virtual", "volatile", "when", "where", "while", "yield",
    ],
    types: &[
        "bool", "byte", "char", "decimal", "double", "dynamic", "float", "int", "long", "nint",
        "nuint", "object", "sbyte", "short", "string", "uint", "ulong", "ushort", "void",
    ],
    sigils: b"@",
    directive_prefix: Some(b'#'),
    pascal_types: true,
    ..BASE
};

pub const KOTLIN: LangSpec = LangSpec {
    name: "Kotlin",
    line_comments: C_COMMENTS,
    block_comments: C_BLOCK,
    keywords: &[
        "abstract", "annotation", "as", "break", "by", "catch", "class", "companion", "const",
        "constructor", "continue", "data", "do", "else", "enum", "false", "final", "finally", "for",
        "fun", "get", "if", "import", "in", "init", "inline", "inner", "interface", "internal", "is",
        "lateinit", "null", "object", "open", "operator", "out", "override", "package", "private",
        "protected", "public", "return", "sealed", "set", "super", "suspend", "this", "throw",
        "true", "try", "typealias", "val", "var", "vararg", "when", "where", "while",
    ],
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const SWIFT: LangSpec = LangSpec {
    name: "Swift",
    line_comments: C_COMMENTS,
    block_comments: C_BLOCK,
    keywords: &[
        "actor", "as", "associatedtype", "async", "await", "break", "case", "catch", "class",
        "continue", "default", "defer", "deinit", "do", "else", "enum", "extension", "fallthrough",
        "false", "fileprivate", "final", "for", "func", "guard", "if", "import", "in", "init",
        "inout", "internal", "is", "let", "mutating", "nil", "open", "operator", "override",
        "private", "protocol", "public", "repeat", "rethrows", "return", "self", "Self", "some",
        "static", "struct", "subscript", "super", "switch", "throw", "throws", "true", "try",
        "typealias", "var", "weak", "where", "while",
    ],
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const LUA: LangSpec = LangSpec {
    name: "Lua",
    line_comments: &["--"],
    block_comments: &[("--[[", "]]")],
    keywords: &[
        "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if",
        "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
        "self", "require",
    ],
    ..BASE
};

pub const DOCKERFILE: LangSpec = LangSpec {
    name: "Dockerfile",
    line_comments: HASH,
    keywords: &[
        "FROM", "AS", "RUN", "CMD", "LABEL", "MAINTAINER", "EXPOSE", "ENV", "ADD", "COPY",
        "ENTRYPOINT", "VOLUME", "USER", "WORKDIR", "ARG", "ONBUILD", "STOPSIGNAL", "HEALTHCHECK",
        "SHELL",
    ],
    case_insensitive: true,
    sigils: b"$",
    comment_needs_space: true,
    ..BASE
};

pub const MAKEFILE: LangSpec = LangSpec {
    name: "Makefile",
    line_comments: HASH,
    keywords: &[
        "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "include", "define", "endef",
        "export", "unexport", "override", "vpath", ".PHONY",
    ],
    key_separators: b":=",
    ..BASE
};

pub const SCALA: LangSpec = LangSpec {
    name: "Scala",
    line_comments: C_COMMENTS,
    block_comments: C_BLOCK,
    keywords: &[
        "abstract", "case", "catch", "class", "def", "do", "else", "enum", "extends", "false",
        "final", "finally", "for", "forSome", "given", "if", "implicit", "import", "lazy", "match",
        "new", "null", "object", "override", "package", "private", "protected", "return",
        "sealed", "super", "then", "this", "throw", "trait", "true", "try", "type", "using", "val",
        "var", "while", "with", "yield",
    ],
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const DART: LangSpec = LangSpec {
    name: "Dart",
    line_comments: C_COMMENTS,
    block_comments: C_BLOCK,
    keywords: &[
        "abstract", "as", "assert", "async", "await", "break", "case", "catch", "class", "const",
        "continue", "covariant", "default", "deferred", "do", "dynamic", "else", "enum", "export",
        "extends", "extension", "external", "factory", "false", "final", "finally", "for", "get",
        "if", "implements", "import", "in", "is", "late", "library", "mixin", "new", "null", "on",
        "operator", "part", "required", "rethrow", "return", "sealed", "set", "static", "super",
        "switch", "this", "throw", "true", "try", "typedef", "var", "while", "with", "yield",
    ],
    types: &["void", "int", "double", "num", "bool", "String", "List", "Map", "Set", "Object", "Future", "Stream"],
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const HASKELL: LangSpec = LangSpec {
    name: "Haskell",
    line_comments: &["--"],
    block_comments: &[("{-", "-}")],
    quotes: b"\"",
    keywords: &[
        "case", "class", "data", "default", "deriving", "do", "else", "family", "forall",
        "foreign", "if", "import", "in", "infix", "infixl", "infixr", "instance", "let", "module",
        "newtype", "of", "qualified", "then", "type", "where", "as", "hiding",
    ],
    ident_extra: b"'",
    pascal_types: true,
    ..BASE
};

pub const ELIXIR: LangSpec = LangSpec {
    name: "Elixir",
    line_comments: HASH,
    keywords: &[
        "after", "alias", "and", "case", "catch", "cond", "def", "defp", "defmacro", "defmacrop",
        "defmodule", "defprotocol", "defimpl", "defstruct", "do", "else", "end", "false", "fn",
        "for", "if", "import", "in", "nil", "not", "or", "quote", "raise", "receive", "require",
        "rescue", "true", "try", "unless", "unquote", "use", "when", "with",
    ],
    ident_extra: b"?!",
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const PERL: LangSpec = LangSpec {
    name: "Perl",
    line_comments: HASH,
    keywords: &[
        "my", "our", "local", "sub", "if", "elsif", "else", "unless", "while", "until", "for",
        "foreach", "last", "next", "redo", "return", "use", "no", "require", "package", "print",
        "printf", "say", "die", "warn", "eval", "do", "and", "or", "not", "eq", "ne", "lt", "gt",
        "le", "ge", "cmp", "undef", "defined", "BEGIN", "END",
    ],
    sigils: b"$@%",
    comment_needs_space: true,
    ..BASE
};

pub const R: LangSpec = LangSpec {
    name: "R",
    line_comments: HASH,
    keywords: &[
        "if", "else", "repeat", "while", "function", "for", "in", "next", "break", "TRUE", "FALSE",
        "NULL", "Inf", "NaN", "NA", "NA_integer_", "NA_real_", "NA_character_", "return",
        "library", "require",
    ],
    ident_extra: b".",
    ..BASE
};

pub const ZIG: LangSpec = LangSpec {
    name: "Zig",
    line_comments: C_COMMENTS,
    keywords: &[
        "addrspace", "align", "allowzero", "and", "anyframe", "anytype", "asm", "async", "await",
        "break", "callconv", "catch", "comptime", "const", "continue", "defer", "else", "enum",
        "errdefer", "error", "export", "extern", "fn", "for", "if", "inline", "linksection",
        "noalias", "noinline", "nosuspend", "opaque", "or", "orelse", "packed", "pub", "resume",
        "return", "struct", "suspend", "switch", "test", "threadlocal", "try", "union",
        "unreachable", "usingnamespace", "var", "volatile", "while", "true", "false", "null",
        "undefined",
    ],
    types: &[
        "i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64", "i128", "u128", "isize", "usize",
        "f16", "f32", "f64", "f80", "f128", "bool", "void", "noreturn", "type", "anyerror",
        "comptime_int", "comptime_float", "c_int", "c_char",
    ],
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const POWERSHELL: LangSpec = LangSpec {
    name: "PowerShell",
    line_comments: HASH,
    block_comments: &[("<#", "#>")],
    keywords: &[
        "begin", "break", "catch", "class", "continue", "data", "do", "dynamicparam", "else",
        "elseif", "end", "enum", "exit", "filter", "finally", "for", "foreach", "function", "if",
        "in", "param", "process", "return", "switch", "throw", "trap", "try", "until", "using",
        "while", "true", "false", "null",
    ],
    case_insensitive: true,
    ident_extra: b"-",
    sigils: b"$",
    comment_needs_space: true,
    ..BASE
};

pub const INI: LangSpec = LangSpec {
    name: "INI",
    line_comments: &[";", "#"],
    keywords: &["true", "false", "yes", "no", "on", "off"],
    case_insensitive: true,
    key_separators: b"=:",
    sections: true,
    ..BASE
};

pub const CLOJURE: LangSpec = LangSpec {
    name: "Clojure",
    line_comments: &[";"],
    quotes: b"\"",
    keywords: &[
        "def", "defn", "defn-", "defmacro", "defmulti", "defmethod", "defprotocol", "defrecord",
        "deftype", "fn", "let", "loop", "recur", "if", "if-not", "when", "when-not", "cond",
        "case", "do", "ns", "require", "import", "try", "catch", "finally", "throw", "nil", "true",
        "false", "and", "or", "not",
    ],
    ident_extra: b"-?!*<>=/.",
    ..BASE
};

pub const CMAKE: LangSpec = LangSpec {
    name: "CMake",
    line_comments: HASH,
    quotes: b"\"",
    keywords: &[
        "add_compile_definitions", "add_compile_options", "add_custom_command",
        "add_custom_target", "add_definitions", "add_dependencies", "add_executable",
        "add_library", "add_subdirectory", "add_test", "cmake_minimum_required", "configure_file",
        "else", "elseif", "endforeach", "endfunction", "endif", "endmacro", "endwhile",
        "enable_testing", "find_package", "foreach", "function", "if", "include",
        "include_directories", "install", "link_directories", "list", "macro", "message",
        "option", "project", "return", "set", "string", "target_compile_definitions",
        "target_compile_options", "target_include_directories", "target_link_libraries",
        "target_sources", "unset", "while",
    ],
    case_insensitive: true,
    sigils: b"$",
    comment_needs_space: true,
    ..BASE
};

pub const PROTOBUF: LangSpec = LangSpec {
    name: "Protocol Buffers",
    line_comments: C_COMMENTS,
    block_comments: C_BLOCK,
    keywords: &[
        "syntax", "edition", "package", "import", "option", "message", "enum", "service", "rpc",
        "returns", "stream", "oneof", "map", "repeated", "optional", "required", "reserved",
        "extend", "extensions", "to", "max", "public", "weak", "true", "false",
    ],
    types: &[
        "double", "float", "int32", "int64", "uint32", "uint64", "sint32", "sint64", "fixed32",
        "fixed64", "sfixed32", "sfixed64", "bool", "string", "bytes",
    ],
    pascal_types: true,
    ..BASE
};

pub const GROOVY: LangSpec = LangSpec {
    name: "Groovy",
    line_comments: C_COMMENTS,
    block_comments: C_BLOCK,
    keywords: &[
        "abstract", "as", "assert", "break", "case", "catch", "class", "const", "continue", "def",
        "default", "do", "else", "enum", "extends", "false", "final", "finally", "for", "goto",
        "if", "implements", "import", "in", "instanceof", "interface", "new", "null", "package",
        "private", "protected", "public", "return", "static", "super", "switch", "this", "throw",
        "throws", "trait", "true", "try", "var", "while",
    ],
    types: &["void", "int", "long", "double", "float", "boolean", "char", "byte", "short", "String"],
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const JULIA: LangSpec = LangSpec {
    name: "Julia",
    line_comments: HASH,
    block_comments: &[("#=", "=#")],
    quotes: b"\"",
    keywords: &[
        "baremodule", "begin", "break", "catch", "const", "continue", "do", "else", "elseif",
        "end", "export", "false", "finally", "for", "function", "global", "if", "import", "in",
        "let", "local", "macro", "module", "mutable", "nothing", "quote", "return", "struct",
        "true", "try", "using", "where", "while", "abstract", "primitive", "type",
    ],
    ident_extra: b"!",
    sigils: b"@",
    pascal_types: true,
    ..BASE
};

pub const NIX: LangSpec = LangSpec {
    name: "Nix",
    line_comments: HASH,
    block_comments: C_BLOCK,
    quotes: b"\"",
    keywords: &[
        "assert", "else", "if", "in", "inherit", "let", "or", "rec", "then", "with", "import",
        "true", "false", "null", "builtins",
    ],
    ident_extra: b"-'",
    ..BASE
};
