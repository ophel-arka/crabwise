## Text, folder and table counts. $count is a number.

count-lines =
    { $count ->
        [one] { $count } riga
       *[other] { $count } righe
    }
count-spans =
    { $count ->
        [one] { $count } intervallo modificato
       *[other] { $count } intervalli modificati
    }
count-additions =
    { $count ->
        [one] { $count } aggiunta
       *[other] { $count } aggiunte
    }
count-removals =
    { $count ->
        [one] { $count } rimozione
       *[other] { $count } rimozioni
    }
count-changes =
    { $count ->
        [one] { $count } modifica
       *[other] { $count } modifiche
    }
count-hidden =
    { $count ->
        [one] { $count } riga nascosta
       *[other] { $count } righe nascoste
    }
count-unimportant =
    { $count ->
        [one] { $count } riga non importante
       *[other] { $count } righe non importanti
    }
count-entries =
    { $count ->
        [one] { $count } voce
       *[other] { $count } voci
    }
count-unverified =
    { $count ->
        [one] { $count } voce non verificata
       *[other] { $count } voci non verificate
    }
count-rows =
    { $count ->
        [one] { $count } riga modificata
       *[other] { $count } righe modificate
    }
count-columns =
    { $count ->
        [one] { $count } colonna modificata
       *[other] { $count } colonne modificate
    }
count-ambiguous =
    { $count ->
        [one] { $count } riga ambigua
       *[other] { $count } righe ambigue
    }
