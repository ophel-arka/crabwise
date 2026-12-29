## File, encoding and grammar errors

error-file-alias = Il risultato del merge coincide con uno degli ingressi.
error-file-readonly = Il file di destinazione è in sola lettura.
error-file-changed = Il risultato è cambiato durante il controllo.
error-file-modified = Il risultato è cambiato dopo l’avvio del merge.
error-file-invalid = Scegli un file normale come destinazione. I collegamenti e le cartelle non sono ammessi.
error-file-unnamed = Manca il nome del file di destinazione.
error-file-name = Il nome del file di destinazione non è valido.
error-utf16-signature = Il file ha una firma UTF-16. Era atteso UTF-8.
error-choose-pair = Seleziona due file già confrontati.
error-choose-json = Scegli un file .json.
error-grammar-reserved = Questo nome di file è riservato a una grammatica originale.
error-grammar-limit = La grammatica supera il limite di 1 MiB.
error-grammar-regular = Scegli un file JSON normale. I collegamenti e le cartelle non sono ammessi.
error-grammar-empty = Il file non contiene grammatiche.
error-grammar-native = Rust usa uno scanner dedicato e non può essere esteso.
error-grammar-fields = Ogni grammatica può contenere al massimo 256 regole lessicali e 128 pesi.
error-invalid-json = JSON della grammatica non valido · { $detail }
error-invalid-profile = Nome del profilo non valido o duplicato { $name }
error-unknown-profile = Profilo sconosciuto { $name }
error-invalid-extension = Estensione non valida { $name }
error-duplicate-extension = Estensione personalizzata ambigua { $name }
error-grammar-parent = Dipendenza mancante, ciclica o fuori ordine nella grammatica { $name }
error-grammar-original = È richiesto un profilo originale autonomo con nome { $name }
error-file-exists = { $path } esiste già
error-invalid-encoding = Sequenza { $codec } non valida al byte { $offset }
error-binary-input = File binario (NUL al byte { $offset })
error-irreversible = Sequenza { $codec } non reversibile al byte { $offset }
error-unrepresentable = Il carattere { $point } al byte UTF-8 { $offset } non è rappresentabile in { $codec }. Scegli UTF-8.
error-roundtrip = La conversione in { $codec } non è reversibile. Scegli UTF-8.
error-initial-bom = Il primo carattere sembra una firma BOM in { $codec }. Scegli UTF-8 con BOM.
error-detail = { $title } · { $detail }

error-alignment-limit = Raggiunto il limite di lavoro per l’allineamento ({ $limit }).
