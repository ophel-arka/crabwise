## Labels and messages with values from the current session

cursor-column = Col. { $column }
active-filters = Filtri ({ $count })
scan-progress = Scansione…  { $count }
compare-progress = Confronto…  { $done } / { $total }
scan-interrupted =
    { $count ->
        [one] Scansione interrotta · { $count } voce da verificare
       *[other] Scansione interrotta · { $count } voci da verificare
    }
# Each argument except the path includes a number and a unit.
folder-summary = { $path }   ·   { $changes }   ·   { $entries }   ·   { $issues }
folder-totals = { $entries }   ·   { $changes }
table-summary = { $rows }   ·   { $columns }   ·   { $ambiguous }
table-cell = Riga { $line }   ·   Byte { $start }..{ $end }
table-keys = Chiave ×{ $count }
table-option = { $label } · { $value }

grammar-summary = Originali { $originals }   ·   Modificate { $modified }   ·   Aggiuntive { $additional }
grammar-imported = Importato { $file }
diff-overwrite =
    Salvare le modifiche e sostituire il file esistente?
    { $path }
merge-overwrite =
    Prima della sostituzione il file verrà ricontrollato.
    { $path }
merge-unresolved =
    { $count ->
        [one] Un conflitto è ancora aperto.
       *[other] Restano { $count } conflitti aperti.
    }
merge-open =
    { $pending ->
        [one] { $pending } / { $total } aperto
       *[other] { $pending } / { $total } aperti
    }
merge-automatic = Auto { $count }
# Keep the marker characters unchanged.
merge-markers =
    { $count ->
        [one] Un conflitto è ancora aperto.
       *[other] Restano { $count } conflitti aperti.
    } La copia includerà i marcatori (<<<<<<<, =======, >>>>>>>). Puoi continuare a risolvere i conflitti in questa finestra.
