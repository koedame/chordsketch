// External scanner for tree-sitter-chordpro.
//
// Purpose: restrict `#` comment recognition to column 0 only.
// Per the ChordPro specification, `#` is a comment marker only at the
// beginning of a line.  Mid-line `#` (e.g. `Play the C# note`) is
// ordinary text.

#include "tree_sitter/parser.h"

enum TokenType {
  COMMENT,
};

void *tree_sitter_chordpro_external_scanner_create(void) { return NULL; }

void tree_sitter_chordpro_external_scanner_destroy(void *payload) {}

unsigned tree_sitter_chordpro_external_scanner_serialize(void *payload,
                                                         char *buffer) {
  return 0;
}

void tree_sitter_chordpro_external_scanner_deserialize(void *payload,
                                                        const char *buffer,
                                                        unsigned length) {}

bool tree_sitter_chordpro_external_scanner_scan(void *payload, TSLexer *lexer,
                                                 const bool *valid_symbols) {
  if (!valid_symbols[COMMENT]) {
    return false;
  }

  // A comment is only valid at the very beginning of a line (column 0).
  // NOTE: CRLF handling depends on `extras: [/\r/]` in grammar.js: the
  // lexer skips the `\r` before calling this scanner, and the `\n` after it
  // resets the column, so after a `\r\n` line ending the scanner sees `#` at
  // column 0 as expected.
  if (lexer->get_column(lexer) != 0) {
    return false;
  }

  if (lexer->lookahead != '#') {
    return false;
  }

  // Consume `#` and the rest of the line. The comment text ends at the last
  // character that is not a `\r`, so the `\r` of a CRLF line ending is not
  // part of the comment and CRLF and LF files give the same node text.
  lexer->advance(lexer, false);
  lexer->mark_end(lexer);
  while (lexer->lookahead != '\n' && lexer->lookahead != '\0' &&
         !lexer->eof(lexer)) {
    bool is_cr = lexer->lookahead == '\r';
    lexer->advance(lexer, false);
    if (!is_cr) {
      lexer->mark_end(lexer);
    }
  }

  lexer->result_symbol = COMMENT;
  return true;
}
