"""Build the bundled list of towns for the offline search from GeoNames (CC BY 4.0).

Pass a folder containing cities5000.zip, ES.zip, alternateNamesV2.zip,
admin1CodesASCII.txt and admin2Codes.txt from
https://download.geonames.org/export/dump/

Every populated place of Spain and, elsewhere, those above 5,000 people. One line
each, the largest first: folded names, name, region, latitude, longitude and
kilometres to frame.
"""
import gzip
from pathlib import Path
import sys
import zipfile

folder = Path(sys.argv[1])
# Those of Cometa and the other two that Spain signs its towns in.
LANGUAGES = {"es", "en", "fr", "de", "ru", "ca", "zh", "zh-CN", "zh-Hans", "eu", "gl"}
# The same as `fold` in crates/core/src/atlas/cartography.rs, which folds what is typed.
FOLD = str.maketrans("áàâäéèêëíìîïóòôöōúùûüñç\u0451-’", "aaaaeeeeiiiiooooouuuunc\u0435 '")


def rows(name):
    text = zipfile.ZipFile(folder / f"{name}.zip").read(f"{name}.txt").decode()
    return [line.split("\t") for line in text.splitlines()]


def regions(name):
    lines = (folder / name).read_text(encoding="utf-8").splitlines()
    return {code: title for code, title, *_ in (line.split("\t") for line in lines)}


def fold(name):
    return name.lower().translate(FOLD)


states, provinces = regions("admin1CodesASCII.txt"), regions("admin2Codes.txt")


def region(row):
    country = row[8]
    if country != "ES":
        name = states.get(f"{country}.{row[10]}", "")
    else:
        name = provinces.get(f"ES.{row[10]}.{row[11]}", "")
        for start in ("Provincia de ", "Província de ", "Province of ", "Provincia da "):
            name = name.removeprefix(start)
    return f"{name}, {country}" if name else country


def line(row):
    name, people = row[1], int(row[14] or 0)
    # «Rosario, El»
    first, comma, article = name.partition(", ")
    if comma and len(article) <= 3:
        name = f"{article} {first}"
    # «Donostia / San Sebastián» answers to both.
    names = dict.fromkeys(map(fold, [name, row[2], *name.split(" / "), *known[row[0]]]))
    km = 40 if people >= 1_000_000 else 24 if people >= 100_000 else 10 if people >= 10_000 else 5
    return "\t".join(["|".join(names), name, region(row), f"{float(row[4]):.3f}",
                      f"{float(row[5]):.3f}", str(km)])


spain = [row for row in rows("ES") if row[6] == "P"]
towns = {(row[12], fold(n)) for row in spain for n in [row[1], *row[3].split(",")]}
# A few town halls have no village of that name: the middle of the municipality will do.
spain += [row for row in rows("ES") if row[7] == "ADM3" and (row[12], fold(row[1])) not in towns]
world = [row for row in rows("cities5000") if row[8] != "ES"]
everyone = sorted(world + spain, key=lambda row: (-int(row[14] or 0), not row[7].startswith("PPLA")))
known = {row[0]: [] for row in everyone}
with zipfile.ZipFile(folder / "alternateNamesV2.zip").open("alternateNamesV2.txt") as names:
    for raw in names:
        _, place, language, name, *_ = raw.decode().rstrip("\n").split("\t")
        if language in LANGUAGES and place in known:
            known[place].append(name)
target = Path(__file__).resolve().parents[1] / "crates/core/assets/towns.tsv.gz"
target.write_bytes(gzip.compress("\n".join(map(line, everyone)).encode(), mtime=0))
print(len(everyone), "towns,", target.stat().st_size, "bytes")
