SheetPeek - a view-only spreadsheet viewer

Setup
1. Put sheetpeek.exe in a permanent folder, e.g. C:\Tools\SheetPeek.
2. In Arke, right-click an Excel file > Open with > choose another app > pick sheetpeek.exe.
   (If you don't see that option, use the full Windows menu.)
3. Windows may warn that the app is unrecognised, because it is not code-signed.
   Choose "More info" > "Run anyway".

Alt+Q in Arke
1. Press Win+R, type shell:startup, Enter.
2. In that folder: right-click > New > Shortcut, and paste
   "C:\Tools\SheetPeek\sheetpeek.exe" --hotkey
3. Double-click the shortcut once to start it now.
Select a spreadsheet in Arke and press Alt+Q. Enter still opens Excel.
To stop it: end sheetpeek.exe in Task Manager and delete the shortcut.

Keys: Ctrl+F search, Enter / Shift+Enter next / previous, Ctrl+O open,
arrows move, Ctrl+C copy the selected cell.

Limits
- View only. Formulas show the values saved by Excel.
- No colours, merged cells, charts, or number formats such as currency or %.
- Password-protected files do not open.
