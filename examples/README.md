# Try Crabwise with Python files

Use these files as text inputs. You can follow the examples without installing Python. To keep the originals, work on copies or press **Ctrl+Alt+S** in the comparison view to save under a new name.

## Compare two revisions

Open **Compare files** from Home. Drag [before/orders.py](diff/before/orders.py) to the left pane and [after/orders.py](diff/after/orders.py) to the right. Press **F7** to visit the next change. On the `FREE_SHIPPING` line, use **Alt+Shift+←** to copy the value `65` to the left. Press **Ctrl+Z** to undo the transfer.

## Merge two changes

Open **Three-way merge** and place [store.py](merge/store.py) on the left, [base.py](merge/base.py) in the middle and [online.py](merge/online.py) on the right. The three conflicts concern free shipping, discounts and the receipt. Try **1**, **F7**, **3**, **F7**, **6**. In the last section, **Combine** keeps both the new heading and the shipping line. Save the result under a new name.

## Run the examples from a terminal

Extract Extras alongside the portable programs. In PowerShell, run these commands from the folder containing `crabwise.exe` to open the same views.

```powershell
.\crabwise.exe examples/diff/before/orders.py examples/diff/after/orders.py
.\crabwise.exe --base examples/merge/base.py examples/merge/store.py examples/merge/online.py
```

You can also try the examples with just the CLI. Exit code `1` means there are differences or unresolved conflicts.

```powershell
.\crabwise-cli.exe compare examples/diff/before/orders.py examples/diff/after/orders.py
.\crabwise-cli.exe merge --base examples/merge/base.py examples/merge/store.py examples/merge/online.py --format json -o result.py
```

Choose an unused output path. The second command reports three conflicts. It leaves `result.py` unwritten until all three are resolved.

On Linux, run the commands from the folder where you extracted Extras. Use `./crabwise` and `./crabwise-cli` for the portable edition, or `crabwise` and `crabwise-cli` for APT installations.
