"""Build the bundled list of towns for the offline search from GeoNames (CC BY 4.0).

Pass a folder containing cities5000.zip, ES.zip, alternateNamesV2.zip,
admin1CodesASCII.txt and admin2Codes.txt from
https://download.geonames.org/export/dump/

Every populated place of Spain and, elsewhere, those above 5,000 people. One line
each, the largest first: folded names, name, region, latitude, longitude and
kilometres to frame.
"""
from collections import defaultdict
import gzip
from math import cos, hypot, radians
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


def spoken(row):
    """The name as it is said: GeoNames has «Rosario, El»."""
    first, comma, article = row[1].partition(", ")
    return f"{article} {first}" if comma and len(article) <= 3 else row[1]


def region(row):
    """Its province in Spain and its state elsewhere, with the country."""
    country = row[8]
    if country != "ES":
        name = states.get(f"{country}.{row[10]}", "")
    else:
        name = provinces.get(f"ES.{row[10]}.{row[11]}", "")
        for start in ("Provincia de ", "Província de ", "Province of ", "Provincia da "):
            name = name.removeprefix(start)
    return f"{name}, {country}" if name else country


def within(row):
    """What tells it from others of that name in its region: municipality or county."""
    if row[8] == "ES":
        return halls.get(row[12], "")
    return provinces.get(f"{row[8]}.{row[10]}.{row[11]}", "")


def near(a, b):
    """Less than 2 km apart."""
    (lat, lon), (north, east) = ([float(n) for n in row[4:6]] for row in (a, b))
    return hypot(lat - north, (lon - east) * cos(radians(lat))) < 2 / 111


def line(row):
    name, people = spoken(row), int(row[14] or 0)
    where, inner = region(row), within(row)
    if len(namesakes[name, where]) > 1 and inner not in ("", name):
        where = f"{inner}, {where}"
    # «Donostia / San Sebastián» answers to both.
    names = dict.fromkeys(fold(n) for same in [row, *twins[row[0]]]
                          for n in [spoken(same), same[2], *spoken(same).split(" / "), *known[same[0]]])
    km = 40 if people >= 1_000_000 else 24 if people >= 100_000 else 10 if people >= 10_000 else 5
    return "\t".join(["|".join(names), name, where, f"{float(row[4]):.3f}",
                      f"{float(row[5]):.3f}", str(km)])


spain = [row for row in rows("ES") if row[6] == "P"]
towns = {}
for row in spain:
    for name in [spoken(row), *row[3].split(",")]:
        towns.setdefault((row[12], fold(name)), row)
# The other rows of a place, by the one that stays: it answers to their names too.
twins = defaultdict(list)
halls = {}
for row in rows("ES"):
    if row[7] == "ADM3":
        halls[row[12]] = spoken(row)
        if town := towns.get((row[12], fold(spoken(row)))):
            twins[town[0]].append(row)
        else:
            # No village of that name: the middle of the municipality will do.
            spain.append(row)
world = [row for row in rows("cities5000") if row[8] != "ES"]
everyone, namesakes = [], defaultdict(list)
for row in sorted(world + spain, key=lambda row: (-int(row[14] or 0), not row[7].startswith("PPLA"))):
    others = namesakes[spoken(row), region(row)]
    # The same place, twice in GeoNames.
    if same := next((other for other in others if near(row, other)), None):
        twins[same[0]] += [row, *twins.pop(row[0], [])]
    else:
        others.append(row)
        everyone.append(row)
known = {row[0]: [] for town in everyone for row in [town, *twins[town[0]]]}
with zipfile.ZipFile(folder / "alternateNamesV2.zip").open("alternateNamesV2.txt") as names:
    for raw in names:
        _, place, language, name, *_ = raw.decode().rstrip("\n").split("\t")
        if language in LANGUAGES and place in known:
            known[place].append(name)
target = Path(__file__).resolve().parents[1] / "crates/core/assets/towns.tsv.gz"
target.write_bytes(gzip.compress("\n".join(map(line, everyone)).encode(), mtime=0))
print(len(everyone), "towns,", target.stat().st_size, "bytes")
