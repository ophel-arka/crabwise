## File, encoding and grammar diagnostics

error-file-alias = merge output aliases an input
error-file-readonly = read-only merge output
error-file-changed = merge output changed while checking it
error-file-modified = merge output changed since the merge started
error-file-invalid = output must be a regular file, not a link or directory
error-file-unnamed = missing output file name
error-file-name = invalid output file name
error-utf16-signature = expected UTF-8, found UTF-16 BOM
error-choose-pair = select a compared file pair
error-choose-json = choose a .json file
error-grammar-reserved = this filename is reserved for an original grammar
error-grammar-limit = exceeds the 1 MiB grammar limit
error-grammar-regular = expected a regular JSON file, not a link or directory
error-grammar-empty = empty grammar bundle
error-grammar-native = rust uses a dedicated lexer and cannot be extended
error-grammar-fields = at most 256 lexical rules and 128 weights per grammar
error-invalid-json = Invalid grammar JSON · { $detail }
error-invalid-profile = Invalid or duplicate profile name { $name }
error-unknown-profile = Unknown profile { $name }
error-invalid-extension = Invalid extension { $name }
error-duplicate-extension = Ambiguous custom extension { $name }
error-grammar-parent = Missing, cyclic or out-of-order grammar dependency { $name }
error-grammar-original = Expected a standalone original profile named { $name }
error-file-exists = { $path } already exists
error-invalid-encoding = Invalid { $codec } at byte { $offset }
error-binary-input = Binary input (NUL at byte { $offset })
error-irreversible = Non-reversible { $codec } sequence at byte { $offset }
error-unrepresentable = { $point } at UTF-8 byte { $offset } cannot be represented in { $codec }. Choose UTF-8.
error-roundtrip = Cannot round-trip { $codec }. Choose UTF-8.
error-initial-bom = The first character looks like a BOM in { $codec }. Choose UTF-8 BOM.
error-detail = { $title } · { $detail }

error-alignment-limit = Alignment work limit reached ({ $limit }).
