import datetime as dt, openpyxl
wb = openpyxl.Workbook()
ws = wb.active
ws.title = "Stock"
rows = [["Item", "Price (₹)", "Date", "Qty"],
        ["Dell Monitor 24", 8450, dt.date(2026, 12, 24), 12],
        ["HP LaserJet Printer", 13200.5, dt.date(2026, 12, 1), 4],
        ["Kingston SSD 1TB", 5100, dt.date(2026, 11, 15), 30],
        ["TP-Link Router", 1350, dt.date(2026, 10, 2), 55]]
for r, row in enumerate(rows):
    for c, v in enumerate(row):
        cell = ws.cell(3 + r, 2 + c, v)
wb.create_sheet("Dealers").append(["Monitor buyers", "Surat"])
wb.create_sheet("Empty")
wb.save("tests/sample.xlsx")
open("tests/sample.csv", "w").write('name,qty\n"SSD, 1TB",5\n')
open("tests/broken.xlsx", "w").write("not a workbook")
big = openpyxl.Workbook(write_only=True)
b = big.create_sheet("Big")
for i in range(100_000):
    b.append([f"Item {i}", i, i * 1.5, "Mumbai", "In stock", f"SKU-{i:06}", 1, 2, 3, 4])
big.save("tests/big.xlsx")
