//! Karkinos Core: Headless, high-performance text editing engine.
//!
//! Provides data structures and algorithms decoupled from graphics and UI:
//! - [`TextBuffer`]: Balanced B-Tree Rope text buffer via `ropey`.
//! - [`UndoStack`]: $O(1)$ Copy-On-Write undo/redo stack with idle typing chunking.
//! - [`LineEnding`]: Robust line ending detection and roundtrip serialization.
//! - [`Document`]: High-level headless document model.
//! - Text algorithms: Word boundary navigation, comment toggling, auto-indentation, and bracket matching.

pub mod atomic_write;
pub mod buffer;
pub mod cargo;
pub mod dap;
pub mod document;
pub mod ending;
pub mod extension_manifest;
pub mod exthost_client;
pub mod git_diff;
pub mod git_status;
pub mod ipc;
pub mod lsp;
pub mod open_vsx;
pub mod platform;
pub mod plugin;
pub mod recovery;
pub mod syntax_ast;
pub mod terminal;
pub mod updater;
pub mod vscode_theme;
pub mod vsix;
pub mod workspace_search;
pub mod text_ops;
pub mod undo;

pub use buffer::TextBuffer;
pub use cargo::{CargoAction, CargoDiagnostic, CargoOutputLine, CargoRunner, CargoStatus};
pub use dap::{DapBreakpoint, DapClient, DapStackFrame, DapState, DapStopReason, DapVariable};
pub use document::Document;
pub use ending::{default_new_file_path, detect_line_ending, serialize_line_ending, LineEnding};
pub use git_diff::{DiffStatus, FileDiffHunks};
pub use git_status::{format_blame_line, read_branch, BlameLine};
pub use lsp::{
    DiagnosticSeverity, InlayHintKind, LspClient, LspCodeAction, LspCompletionItem, LspDiagnostic,
    LspHover, LspInlayHint, LspLocation, LspPosition, LspRange, LspTextEdit, LspWorkspaceEdit,
};
pub use open_vsx::{OpenVsxClient, OpenVsxExtension, OpenVsxSearchResult};
pub use platform::{configure_background_command, path_to_uri, uri_to_path};
pub use plugin::{Plugin, PluginCommand, PluginContext, PluginManager};
pub use recovery::RecoveryEntry;
pub use syntax_ast::{
    AstEngine, AstHighlightSpan, AstLanguage, AstNodeInfo, DocumentSymbol, FoldingKind,
    FoldingRange, ScopeHeader, SemanticTokenType, SymbolKind,
};
pub use terminal::{PtyTerminal, TerminalCell, TerminalColor, TerminalSnapshot};
pub use workspace_search::{FileMatches, SearchEvent, SearchMatch, SearchQuery, WorkspaceSearch};
pub use text_ops::{
    char_to_byte, closing_delimiter, col_from_visual_col, dedent_line, find_matching_bracket,
    indent_line, inherited_indent, is_closing_delimiter, is_empty_pair_around, is_word_char,
    line_char_count, line_visual_char_count, next_word_pos, prev_word_pos, toggle_comment_range,
    visual_col_at, word_range_at, BracketMatch, DEFAULT_TAB_SIZE,
};
pub use undo::{
    should_snapshot_immediately, ChunkTracker, Edit, EditAction, UndoStack, CHUNK_TIMEOUT,
    MAX_UNDO_EDITS,
};
