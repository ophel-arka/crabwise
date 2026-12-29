## Labels and messages with values supplied by the session

cursor-column = Col. { $column }
active-filters = Filters ({ $count })
scan-progress = Scanning…  { $count }
compare-progress = Comparing…  { $done } / { $total }
scan-interrupted =
    { $count ->
        [one] Scan interrupted · { $count } entry not checked
       *[other] Scan interrupted · { $count } entries not checked
    }
# Each argument except the path includes a localized count and its noun.
folder-summary = { $path }   ·   { $changes }   ·   { $entries }   ·   { $issues }
folder-totals = { $entries }   ·   { $changes }
table-summary = { $rows }   ·   { $columns }   ·   { $ambiguous }
table-cell = Line { $line }   ·   Bytes { $start }..{ $end }
table-keys = Key ×{ $count }
table-option = { $label } · { $value }

grammar-summary = Originals { $originals }   ·   Modified { $modified }   ·   Additional { $additional }
grammar-imported = Imported { $file }
diff-overwrite =
    Save changes and replace the existing file?
    { $path }
merge-overwrite =
    The file will be checked again before replacement.
    { $path }
merge-unresolved =
    { $count ->
        [one] One conflict is still open.
       *[other] { $count } conflicts are still open.
    }
merge-open = { $pending } / { $total } open
merge-automatic = Auto { $count }
# The marker characters must remain literal.
merge-markers =
    { $count ->
        [one] One conflict is still open.
       *[other] { $count } conflicts are still open.
    } The copy will include markers (<<<<<<<, =======, >>>>>>>). You can continue resolving conflicts in this window.
